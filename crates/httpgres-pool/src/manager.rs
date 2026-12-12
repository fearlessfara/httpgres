use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use httpgres_protocol::{CredentialIdentity, ParsedCredentials};
use thiserror::Error;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio_postgres::{Client, Config, NoTls};
use tracing::{debug, warn};

#[derive(Debug, Clone)]
pub struct UpstreamConfig {
    pub host: String,
    pub port: u16,
    pub connect_timeout: Duration,
    pub application_name: String,
}

#[derive(Debug, Clone)]
pub struct PoolConfig {
    pub max_pools: usize,
    pub max_connections_per_pool: usize,
    pub max_connections_global: usize,
    pub idle_timeout: Duration,
    pub max_lifetime: Duration,
    pub acquire_timeout: Duration,
    pub statement_timeout: Duration,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self {
            max_pools: 64,
            max_connections_per_pool: 8,
            max_connections_global: 100,
            idle_timeout: Duration::from_secs(60),
            max_lifetime: Duration::from_secs(30 * 60),
            acquire_timeout: Duration::from_secs(5),
            statement_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct PoolKey {
    database: String,
    username: String,
    identity: CredentialIdentity,
}

impl std::fmt::Debug for PoolKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PoolKey")
            .field("database", &self.database)
            .field("username", &self.username)
            .field("identity", &"***")
            .finish()
    }
}

struct IdleConn {
    client: Client,
    created_at: Instant,
    last_used: Instant,
}

struct IdentityPool {
    /// Opaque id used in metrics (never a password hash).
    pool_id: u64,
    database: String,
    username: String,
    password: String,
    semaphore: Arc<Semaphore>,
    idle: Mutex<Vec<IdleConn>>,
}

pub struct PooledClient {
    client: Option<Client>,
    created_at: Instant,
    pool: Arc<IdentityPool>,
    manager: Arc<PoolManagerInner>,
    _permit: OwnedSemaphorePermit,
    _global: OwnedSemaphorePermit,
}

impl PooledClient {
    pub fn client(&mut self) -> &mut Client {
        self.client.as_mut().expect("client present")
    }
}

impl Drop for PooledClient {
    fn drop(&mut self) {
        if let Some(client) = self.client.take() {
            let pool = Arc::clone(&self.pool);
            let manager = Arc::clone(&self.manager);
            let created_at = self.created_at;
            tokio::spawn(async move {
                manager.recycle(pool, client, created_at).await;
            });
        }
    }
}

#[derive(Debug, Error)]
pub enum PoolError {
    #[error("authentication failed")]
    AuthFailed,
    #[error("too many pools")]
    TooManyPools,
    #[error("connection acquire timed out")]
    AcquireTimeout,
    #[error("upstream connection error")]
    Connect(#[source] tokio_postgres::Error),
    #[error("postgres error")]
    Postgres(#[source] tokio_postgres::Error),
    #[error("failed to configure session")]
    SessionSetup(#[source] tokio_postgres::Error),
}

struct PoolManagerInner {
    upstream: UpstreamConfig,
    config: PoolConfig,
    pools: Mutex<HashMap<PoolKey, Arc<IdentityPool>>>,
    global_sem: Arc<Semaphore>,
    next_pool_id: AtomicU64,
}

pub struct PoolManager {
    inner: Arc<PoolManagerInner>,
}

impl PoolManager {
    pub fn new(upstream: UpstreamConfig, config: PoolConfig) -> Self {
        let global_sem = Arc::new(Semaphore::new(config.max_connections_global));
        Self {
            inner: Arc::new(PoolManagerInner {
                upstream,
                config,
                pools: Mutex::new(HashMap::new()),
                global_sem,
                next_pool_id: AtomicU64::new(1),
            }),
        }
    }

    pub fn config(&self) -> &PoolConfig {
        &self.inner.config
    }

    pub fn upstream(&self) -> &UpstreamConfig {
        &self.inner.upstream
    }

    pub async fn acquire(&self, creds: &ParsedCredentials) -> Result<PooledClient, PoolError> {
        let key = PoolKey {
            database: creds.database.clone(),
            username: creds.username.clone(),
            identity: creds.identity,
        };

        let pool = {
            let pools = self.inner.pools.lock().await;
            if let Some(existing) = pools.get(&key) {
                Arc::clone(existing)
            } else {
                if pools.len() >= self.inner.config.max_pools {
                    return Err(PoolError::TooManyPools);
                }
                // Validate credentials before inserting a pool entry.
                drop(pools);
                self.validate_credentials(creds).await?;
                let mut pools = self.inner.pools.lock().await;
                if let Some(existing) = pools.get(&key) {
                    Arc::clone(existing)
                } else {
                    if pools.len() >= self.inner.config.max_pools {
                        return Err(PoolError::TooManyPools);
                    }
                    let pool_id = self.inner.next_pool_id.fetch_add(1, Ordering::Relaxed);
                    let pool = Arc::new(IdentityPool {
                        pool_id,
                        database: creds.database.clone(),
                        username: creds.username.clone(),
                        password: creds.password.clone(),
                        semaphore: Arc::new(Semaphore::new(
                            self.inner.config.max_connections_per_pool,
                        )),
                        idle: Mutex::new(Vec::new()),
                    });
                    pools.insert(key, Arc::clone(&pool));
                    metrics::gauge!("httpgres_pools").set(pools.len() as f64);
                    debug!(pool_id, database = %pool.database, user = %pool.username, "created identity pool");
                    pool
                }
            }
        };

        let acquire = async {
            let global = self
                .inner
                .global_sem
                .clone()
                .acquire_owned()
                .await
                .expect("semaphore open");
            let permit = pool
                .semaphore
                .clone()
                .acquire_owned()
                .await
                .expect("semaphore open");
            Ok::<_, PoolError>((global, permit))
        };

        let (global, permit) = tokio::time::timeout(self.inner.config.acquire_timeout, acquire)
            .await
            .map_err(|_| PoolError::AcquireTimeout)??;

        // Try idle connection first.
        {
            let mut idle = pool.idle.lock().await;
            let now = Instant::now();
            while let Some(conn) = idle.pop() {
                let expired = now.duration_since(conn.created_at) > self.inner.config.max_lifetime
                    || now.duration_since(conn.last_used) > self.inner.config.idle_timeout;
                if expired || conn.client.is_closed() {
                    continue;
                }
                metrics::counter!("httpgres_pool_acquire_total", "result" => "reuse").increment(1);
                return Ok(PooledClient {
                    client: Some(conn.client),
                    created_at: conn.created_at,
                    pool: Arc::clone(&pool),
                    manager: Arc::clone(&self.inner),
                    _permit: permit,
                    _global: global,
                });
            }
        }

        let client = self
            .connect_with_password(&pool.username, &pool.password, &pool.database)
            .await?;
        metrics::counter!("httpgres_pool_acquire_total", "result" => "new").increment(1);
        Ok(PooledClient {
            client: Some(client),
            created_at: Instant::now(),
            pool: Arc::clone(&pool),
            manager: Arc::clone(&self.inner),
            _permit: permit,
            _global: global,
        })
    }

    async fn validate_credentials(&self, creds: &ParsedCredentials) -> Result<(), PoolError> {
        match self
            .connect_with_password(&creds.username, &creds.password, &creds.database)
            .await
        {
            Ok(client) => {
                // Drop immediately; pool will create fresh connections as needed.
                drop(client);
                Ok(())
            }
            Err(PoolError::Connect(e)) if is_auth_error(&e) => {
                metrics::counter!("httpgres_auth_failures_total").increment(1);
                Err(PoolError::AuthFailed)
            }
            Err(e) => Err(e),
        }
    }

    async fn connect_with_password(
        &self,
        username: &str,
        password: &str,
        database: &str,
    ) -> Result<Client, PoolError> {
        let mut cfg = Config::new();
        cfg.host(&self.inner.upstream.host);
        cfg.port(self.inner.upstream.port);
        cfg.user(username);
        cfg.password(password);
        cfg.dbname(database);
        cfg.application_name(&self.inner.upstream.application_name);
        cfg.connect_timeout(self.inner.upstream.connect_timeout);

        let connect = cfg.connect(NoTls);
        let (client, connection) =
            match tokio::time::timeout(self.inner.upstream.connect_timeout, connect).await {
                Ok(Ok(pair)) => pair,
                Ok(Err(e)) => {
                    if is_auth_error(&e) {
                        metrics::counter!("httpgres_auth_failures_total").increment(1);
                        return Err(PoolError::AuthFailed);
                    }
                    return Err(PoolError::Connect(e));
                }
                Err(_) => return Err(PoolError::AcquireTimeout),
            };

        tokio::spawn(async move {
            if let Err(e) = connection.await {
                warn!(error = %e, "postgres connection closed");
            }
        });

        let timeout_ms = self.inner.config.statement_timeout.as_millis() as i64;
        client
            .batch_execute(&format!(
                "SET statement_timeout = {timeout_ms}; SET idle_in_transaction_session_timeout = {timeout_ms}"
            ))
            .await
            .map_err(PoolError::SessionSetup)?;

        Ok(client)
    }

    pub async fn pool_stats(&self) -> (usize, usize) {
        let pools = self.inner.pools.lock().await;
        let pool_count = pools.len();
        let mut idle = 0usize;
        for p in pools.values() {
            idle += p.idle.lock().await.len();
        }
        (pool_count, idle)
    }

    /// Drop idle connections past idle timeout or max lifetime.
    /// Returns the number of connections removed.
    pub async fn cleanup_idle(&self) -> usize {
        let pools = self.inner.pools.lock().await;
        let now = Instant::now();
        let mut removed = 0usize;
        for pool in pools.values() {
            let mut idle = pool.idle.lock().await;
            let before = idle.len();
            idle.retain(|conn| {
                let expired = now.duration_since(conn.created_at) > self.inner.config.max_lifetime
                    || now.duration_since(conn.last_used) > self.inner.config.idle_timeout
                    || conn.client.is_closed();
                !expired
            });
            removed += before.saturating_sub(idle.len());
            metrics::gauge!("httpgres_idle_connections", "pool_id" => pool.pool_id.to_string())
                .set(idle.len() as f64);
        }
        removed
    }
}

impl PoolManagerInner {
    async fn recycle(
        self: Arc<Self>,
        pool: Arc<IdentityPool>,
        client: Client,
        created_at: Instant,
    ) {
        if client.is_closed() {
            return;
        }
        let now = Instant::now();
        if now.duration_since(created_at) > self.config.max_lifetime {
            return;
        }
        // Reset session state before reuse.
        if let Err(e) = client
            .batch_execute(
                "ROLLBACK; DISCARD ALL; SET statement_timeout TO DEFAULT; SET idle_in_transaction_session_timeout TO DEFAULT",
            )
            .await
        {
            debug!(error = %e, "discarding broken connection");
            return;
        }
        let timeout_ms = self.config.statement_timeout.as_millis() as i64;
        if let Err(e) = client
            .batch_execute(&format!(
                "SET statement_timeout = {timeout_ms}; SET idle_in_transaction_session_timeout = {timeout_ms}"
            ))
            .await
        {
            debug!(error = %e, "failed to restore timeouts");
            return;
        }

        let mut idle = pool.idle.lock().await;
        idle.push(IdleConn {
            client,
            created_at,
            last_used: Instant::now(),
        });
        metrics::gauge!("httpgres_idle_connections", "pool_id" => pool.pool_id.to_string())
            .set(idle.len() as f64);
    }
}

fn is_auth_error(err: &tokio_postgres::Error) -> bool {
    if let Some(db) = err.as_db_error() {
        let code = db.code().code();
        return code == "28P01" || code == "28000" || code == "3D000";
    }
    let msg = err.to_string().to_lowercase();
    msg.contains("password") || msg.contains("authentication") || msg.contains("does not exist")
}
