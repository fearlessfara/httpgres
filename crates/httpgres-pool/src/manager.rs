use std::collections::HashMap;
use std::pin::pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use httpgres_protocol::{CredentialIdentity, ParsedCredentials};
use thiserror::Error;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio_postgres::{Client, Config, NoTls};
use tracing::{debug, warn};

use crate::budget::{BudgetPermit, ConnectionBudget};
use crate::session::sql_may_dirty_session;
use crate::stmt_cache::{CachedStmt, StmtLru};
use crate::tls::UpstreamTls;
use crate::wait::IdleWait;

#[derive(Debug, Clone)]
pub struct UpstreamConfig {
    pub host: String,
    pub port: u16,
    pub connect_timeout: Duration,
    pub application_name: String,
    pub tls: UpstreamTls,
}

impl Default for UpstreamConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 5432,
            connect_timeout: Duration::from_secs(5),
            application_name: "httpgres".into(),
            tls: UpstreamTls::Disable,
        }
    }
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
    /// How often an identity pool re-checks credentials (password revocation).
    pub revalidate_interval: Duration,
    /// Max cached prepared statements per physical connection.
    pub max_cached_statements: usize,
    /// Max pending acquire waiters per identity pool (`0` = unlimited).
    pub max_pending_acquires_per_pool: usize,
    /// Max pending acquire waiters process-wide (`0` = unlimited).
    pub max_pending_acquires_global: usize,
    /// Experimental: uncached one-shots use `query_typed` (single Parse+Bind+
    /// Describe+Execute+Sync exchange) and skip statement-cache insertion.
    /// Cached hits still use the prepared path. Default off.
    pub typed_oneshot: bool,
    /// Max in-flight statement executes per batch on one connection.
    /// `1` = sequential (safe default); higher values pipeline Bind+Execute.
    /// Clamped to `1..=32` at use sites.
    pub batch_exec_pipeline_depth: usize,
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
            revalidate_interval: Duration::from_secs(5 * 60),
            max_cached_statements: 64,
            max_pending_acquires_per_pool: 0,
            max_pending_acquires_global: 0,
            typed_oneshot: false,
            batch_exec_pipeline_depth: 1,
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

/// Logical key for rotation: same db+user, any password identity.
#[derive(Clone, PartialEq, Eq, Hash)]
struct UserDbKey {
    database: String,
    username: String,
}

struct IdleConn {
    client: Client,
    created_at: Instant,
    last_used: Instant,
    /// Prepared statements survive light recycle (no DISCARD ALL).
    stmts: StmtLru,
    /// Held for the full physical lifetime of this connection (including idle).
    pool_permit: OwnedSemaphorePermit,
    global: BudgetPermit,
}

struct IdentityPool {
    /// Opaque id used in metrics (never a password hash).
    pool_id: u64,
    database: String,
    username: String,
    password: String,
    #[allow(dead_code)]
    identity: CredentialIdentity,
    semaphore: Arc<Semaphore>,
    idle: Mutex<Vec<IdleConn>>,
    /// Fair idle wake gate (`notify_one` for single returns; `notify_all` for
    /// multi-slot frees / eviction). See [`crate::wait`].
    idle_wait: Arc<IdleWait>,
    /// Single-flight gate for auth / revalidation.
    auth_lock: Mutex<()>,
    last_validated: Mutex<Instant>,
    /// Active checkouts (not idle). Used for empty-pool eviction.
    active: AtomicU64,
    /// Pending acquire waiters admitted against per-pool limit.
    pending_acquires: AtomicUsize,
}

pub struct PooledClient {
    client: Option<Client>,
    created_at: Instant,
    pool: Arc<IdentityPool>,
    manager: Arc<PoolManagerInner>,
    pool_permit: Option<OwnedSemaphorePermit>,
    global: Option<BudgetPermit>,
    stmts: StmtLru,
    /// When true, recycle must DISCARD ALL (session state may be dirty).
    session_dirty: bool,
    /// When true, recycle must `ROLLBACK` (open/aborted txn or cancel). Clean
    /// single-statement success paths leave this false to skip a round-trip.
    needs_rollback: bool,
}

impl PooledClient {
    pub fn client(&mut self) -> &mut Client {
        self.client.as_mut().expect("client present")
    }

    /// Cancel token for the in-progress query on this connection.
    pub fn cancel_token(&self) -> tokio_postgres::CancelToken {
        self.client.as_ref().expect("client present").cancel_token()
    }

    /// Mark the session as needing a full `DISCARD ALL` on recycle.
    pub fn mark_dirty(&mut self) {
        self.session_dirty = true;
        self.needs_rollback = true;
    }

    pub fn is_dirty(&self) -> bool {
        self.session_dirty
    }

    /// Mark that recycle must issue `ROLLBACK` (batch txn / cancel / unsure).
    pub fn mark_needs_rollback(&mut self) {
        self.needs_rollback = true;
    }

    pub fn clear_needs_rollback(&mut self) {
        self.needs_rollback = false;
    }

    /// Cache lookup without preparing. Touches LRU on hit.
    pub fn get_cached_stmt(&mut self, sql: &str) -> Option<CachedStmt> {
        let hit = self.stmts.get(sql);
        if hit.is_some() {
            metrics::counter!("httpgres_stmt_cache_total", "result" => "hit").increment(1);
        }
        hit
    }

    /// Prepare without inserting into the per-connection LRU.
    ///
    /// Dropping the returned [`CachedStmt`] closes the server-side statement.
    /// Used for metadata-only fallback after typed oneshot empty results.
    pub async fn prepare_ephemeral(&mut self, sql: &str) -> Result<CachedStmt, PoolError> {
        let may_dirty = sql_may_dirty_session(sql);
        let prepare_started = Instant::now();
        let stmt = self
            .client()
            .prepare(sql)
            .await
            .map_err(PoolError::Postgres)?;
        metrics::histogram!("httpgres_statement_prepare_duration_seconds")
            .record(prepare_started.elapsed().as_secs_f64());
        Ok(CachedStmt::new(stmt, may_dirty, sql))
    }

    /// Prepare with a per-connection LRU cache (survives light recycle).
    /// Returns statement handle, dirty classification, and row encode plan.
    pub async fn prepare_cached(&mut self, sql: &str) -> Result<CachedStmt, PoolError> {
        if let Some(cached) = self.stmts.get(sql) {
            metrics::counter!("httpgres_stmt_cache_total", "result" => "hit").increment(1);
            return Ok(cached);
        }
        metrics::counter!("httpgres_stmt_cache_total", "result" => "miss").increment(1);
        let max = self.manager.config.max_cached_statements.max(1);
        let may_dirty = sql_may_dirty_session(sql);
        let prepare_started = Instant::now();
        let stmt = self
            .client()
            .prepare(sql)
            .await
            .map_err(PoolError::Postgres)?;
        metrics::histogram!("httpgres_statement_prepare_duration_seconds")
            .record(prepare_started.elapsed().as_secs_f64());
        let entry = CachedStmt::new(stmt, may_dirty, sql);
        if self
            .stmts
            .insert(sql.to_string(), entry.clone(), max)
            .is_some()
        {
            // Evicted handle is dropped; server-side prepare is cleared on
            // DISCARD ALL / connection close (bounded by max_cached_statements).
            metrics::counter!("httpgres_stmt_cache_total", "result" => "evict").increment(1);
        }
        metrics::gauge!("httpgres_stmt_cache_plan_bytes").set(self.stmts.plan_bytes() as f64);
        Ok(entry)
    }

    pub fn typed_oneshot_enabled(&self) -> bool {
        self.manager.config.typed_oneshot
    }

    pub fn batch_exec_pipeline_depth(&self) -> usize {
        crate::execute::clamp_batch_pipeline_depth(self.manager.config.batch_exec_pipeline_depth)
    }

    /// Resolve many SQL strings: cache hits first, then bounded pipelined
    /// prepares for distinct misses on the same physical connection.
    ///
    /// `tokio-postgres` queues concurrent `prepare` futures on one `Client`,
    /// so overlapping Parse/Describe round-trips without reordering results.
    /// Bound keeps a large unique batch from flooding the backend. Does not
    /// retry failures (caller owns idempotency / txn semantics).
    pub async fn prepare_cached_many(
        &mut self,
        sqls: &[&str],
    ) -> Result<Vec<CachedStmt>, PoolError> {
        use std::collections::HashMap;

        /// Max concurrent prepare misses in flight on one connection.
        const PREPARE_PIPELINE_BOUND: usize = 8;

        let mut unique_order: Vec<&str> = Vec::with_capacity(sqls.len());
        let mut seen: HashMap<&str, ()> = HashMap::with_capacity(sqls.len());
        for sql in sqls {
            if seen.insert(sql, ()).is_none() {
                unique_order.push(sql);
            }
        }

        let mut by_sql: HashMap<&str, CachedStmt> = HashMap::with_capacity(unique_order.len());
        let mut misses: Vec<&str> = Vec::new();
        for sql in &unique_order {
            if let Some(cached) = self.stmts.get(sql) {
                metrics::counter!("httpgres_stmt_cache_total", "result" => "hit").increment(1);
                by_sql.insert(*sql, cached);
            } else {
                misses.push(*sql);
            }
        }

        let max = self.manager.config.max_cached_statements.max(1);
        for chunk in misses.chunks(PREPARE_PIPELINE_BOUND) {
            for _ in chunk {
                metrics::counter!("httpgres_stmt_cache_total", "result" => "miss").increment(1);
            }
            // Borrow Client only for the pipelined prepares; release before
            // mutating the statement LRU.
            let prepare_started = Instant::now();
            let prepared = {
                let pg = self.client.as_ref().expect("client present");
                let futs: Vec<_> = chunk.iter().map(|sql| pg.prepare(sql)).collect();
                futures_util::future::join_all(futs).await
            };
            metrics::histogram!("httpgres_statement_prepare_duration_seconds")
                .record(prepare_started.elapsed().as_secs_f64());
            for (sql, result) in chunk.iter().zip(prepared) {
                let stmt = result.map_err(PoolError::Postgres)?;
                let entry = CachedStmt::new(stmt, sql_may_dirty_session(sql), sql);
                if self
                    .stmts
                    .insert((*sql).to_string(), entry.clone(), max)
                    .is_some()
                {
                    metrics::counter!("httpgres_stmt_cache_total", "result" => "evict")
                        .increment(1);
                }
                by_sql.insert(*sql, entry);
            }
        }

        let mut out = Vec::with_capacity(sqls.len());
        for sql in sqls {
            out.push(
                by_sql
                    .get(sql)
                    .cloned()
                    .expect("every SQL prepared or cached"),
            );
        }
        metrics::gauge!("httpgres_stmt_cache_plan_bytes").set(self.stmts.plan_bytes() as f64);
        Ok(out)
    }
}

impl Drop for PooledClient {
    fn drop(&mut self) {
        let client = self.client.take();
        let pool_permit = self.pool_permit.take();
        let global = self.global.take();
        let (Some(client), Some(pool_permit), Some(global)) = (client, pool_permit, global) else {
            return;
        };
        let pool = Arc::clone(&self.pool);
        let manager = Arc::clone(&self.manager);
        let created_at = self.created_at;
        let stmts = std::mem::take(&mut self.stmts);
        let dirty = self.session_dirty;
        let needs_rollback = self.needs_rollback;
        pool.active.fetch_sub(1, Ordering::Relaxed);
        manager.record_active_delta(-1);
        tokio::spawn(async move {
            manager
                .recycle(
                    pool,
                    client,
                    created_at,
                    pool_permit,
                    global,
                    stmts,
                    dirty,
                    needs_rollback,
                )
                .await;
        });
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
    /// Pending acquire queue is at the configured limit (admission control).
    #[error("connection pool overloaded")]
    AcquireOverloaded,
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
    budget: ConnectionBudget,
    next_pool_id: AtomicU64,
    /// Aggregate active checkouts across all identity pools (no pool_id label).
    total_active: AtomicU64,
    /// Aggregate idle connections across all identity pools (no pool_id label).
    total_idle: AtomicU64,
    /// Requests currently blocked on idle wait (no pool_id label).
    waiting: AtomicU64,
    /// Global pending acquire admissions (when max_pending_acquires_global > 0).
    pending_acquires_global: AtomicUsize,
}

impl PoolManagerInner {
    fn record_active_delta(&self, delta: i64) {
        let n = if delta >= 0 {
            self.total_active
                .fetch_add(delta as u64, Ordering::Relaxed)
                .saturating_add(delta as u64)
        } else {
            let sub = (-delta) as u64;
            self.total_active
                .fetch_sub(sub, Ordering::Relaxed)
                .saturating_sub(sub)
        };
        metrics::gauge!("httpgres_pool_active_connections").set(n as f64);
    }

    fn record_idle_delta(&self, delta: i64) {
        let n = if delta >= 0 {
            self.total_idle
                .fetch_add(delta as u64, Ordering::Relaxed)
                .saturating_add(delta as u64)
        } else {
            let sub = (-delta) as u64;
            self.total_idle
                .fetch_sub(sub, Ordering::Relaxed)
                .saturating_sub(sub)
        };
        metrics::gauge!("httpgres_pool_idle_connections").set(n as f64);
    }

    fn inc_waiting(&self) {
        let n = self.waiting.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        metrics::gauge!("httpgres_pool_waiting_requests").set(n as f64);
    }

    fn dec_waiting(&self) {
        let n = self.waiting.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
        metrics::gauge!("httpgres_pool_waiting_requests").set(n as f64);
    }
}

/// RAII guard that tracks pool waiters for the waiting gauge.
struct WaitingGuard<'a> {
    inner: &'a PoolManagerInner,
}

impl<'a> WaitingGuard<'a> {
    fn enter(inner: &'a PoolManagerInner) -> Self {
        inner.inc_waiting();
        Self { inner }
    }
}

impl Drop for WaitingGuard<'_> {
    fn drop(&mut self) {
        self.inner.dec_waiting();
    }
}

/// RAII admission slot for bounded pending acquires (per-pool and/or global).
struct AdmissionGuard<'a> {
    inner: &'a PoolManagerInner,
    pool: &'a IdentityPool,
    holds_pool: bool,
    holds_global: bool,
}

impl<'a> AdmissionGuard<'a> {
    fn try_enter(
        inner: &'a PoolManagerInner,
        pool: &'a IdentityPool,
    ) -> Result<Self, PoolError> {
        let mut guard = Self {
            inner,
            pool,
            holds_pool: false,
            holds_global: false,
        };

        let max_global = inner.config.max_pending_acquires_global;
        if max_global > 0 {
            let prev = inner
                .pending_acquires_global
                .fetch_add(1, Ordering::AcqRel);
            if prev >= max_global {
                inner
                    .pending_acquires_global
                    .fetch_sub(1, Ordering::AcqRel);
                metrics::counter!("httpgres_pool_acquire_total", "result" => "overloaded")
                    .increment(1);
                return Err(PoolError::AcquireOverloaded);
            }
            guard.holds_global = true;
        }

        let max_pool = inner.config.max_pending_acquires_per_pool;
        if max_pool > 0 {
            let prev = pool.pending_acquires.fetch_add(1, Ordering::AcqRel);
            if prev >= max_pool {
                pool.pending_acquires.fetch_sub(1, Ordering::AcqRel);
                metrics::counter!("httpgres_pool_acquire_total", "result" => "overloaded")
                    .increment(1);
                return Err(PoolError::AcquireOverloaded);
            }
            guard.holds_pool = true;
        }

        Ok(guard)
    }
}

impl Drop for AdmissionGuard<'_> {
    fn drop(&mut self) {
        if self.holds_pool {
            self.pool.pending_acquires.fetch_sub(1, Ordering::AcqRel);
        }
        if self.holds_global {
            self.inner
                .pending_acquires_global
                .fetch_sub(1, Ordering::AcqRel);
        }
    }
}

pub struct PoolManager {
    inner: Arc<PoolManagerInner>,
}

impl PoolManager {
    pub fn new(upstream: UpstreamConfig, config: PoolConfig) -> Self {
        let budget = ConnectionBudget::new(config.max_connections_global);
        Self::with_budget(upstream, config, budget)
    }

    pub fn with_budget(
        upstream: UpstreamConfig,
        config: PoolConfig,
        budget: ConnectionBudget,
    ) -> Self {
        Self {
            inner: Arc::new(PoolManagerInner {
                upstream,
                config,
                pools: Mutex::new(HashMap::new()),
                budget,
                next_pool_id: AtomicU64::new(1),
                total_active: AtomicU64::new(0),
                total_idle: AtomicU64::new(0),
                waiting: AtomicU64::new(0),
                pending_acquires_global: AtomicUsize::new(0),
            }),
        }
    }

    pub fn config(&self) -> &PoolConfig {
        &self.inner.config
    }

    pub fn upstream(&self) -> &UpstreamConfig {
        &self.inner.upstream
    }

    pub fn budget(&self) -> &ConnectionBudget {
        &self.inner.budget
    }

    pub async fn acquire(&self, creds: &ParsedCredentials) -> Result<PooledClient, PoolError> {
        let pool = self.get_or_create_pool(creds).await?;

        // Revalidate credentials periodically (password revocation).
        self.maybe_revalidate(&pool, creds).await?;

        let deadline = Instant::now() + self.inner.config.acquire_timeout;

        // Fairness: when waiters are already queued, new arrivals must join
        // the FIFO wait path instead of stealing idle / creating connections.
        if !pool.idle_wait.has_waiters() {
            // Prefer idle first — idle connections already hold permits.
            if let Some(pooled) = self.try_take_idle(&pool).await {
                return Ok(pooled);
            }

            // Try to open a new physical connection without blocking.
            if let Some(pooled) = self.try_connect_new(&pool).await? {
                return Ok(pooled);
            }
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            metrics::counter!("httpgres_pool_acquire_timeouts_total").increment(1);
            return Err(PoolError::AcquireTimeout);
        }

        // Bounded admission before entering the wait path.
        let _admission = AdmissionGuard::try_enter(&self.inner, &pool)?;
        let _waiting = WaitingGuard::enter(&self.inner);
        let mut wait_guard = pool.idle_wait.begin_wait();
        let wait_started = Instant::now();

        // Stay in one WaitGuard session across notify wakeups so cancel
        // relay and waiter accounting stay correct.
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                metrics::counter!("httpgres_pool_acquire_timeouts_total").increment(1);
                return Err(PoolError::AcquireTimeout);
            }

            // Race-free: register Notified interest BEFORE the final idle
            // / connect check so a return between check and await wakes us.
            let mut notified = pin!(pool.idle_wait.notified());
            let _ = notified.as_mut().enable();

            if let Some(pooled) = self.try_take_idle(&pool).await {
                wait_guard.mark_acquired();
                metrics::histogram!("httpgres_pool_wait_duration_seconds")
                    .record(wait_started.elapsed().as_secs_f64());
                return Ok(pooled);
            }
            match self.try_connect_new(&pool).await {
                Ok(Some(pooled)) => {
                    wait_guard.mark_acquired();
                    metrics::histogram!("httpgres_pool_wait_duration_seconds")
                        .record(wait_started.elapsed().as_secs_f64());
                    return Ok(pooled);
                }
                Ok(None) => {}
                Err(e) => return Err(e),
            }

            match tokio::time::timeout(remaining, notified.as_mut()).await {
                Ok(()) => {
                    metrics::histogram!("httpgres_pool_wait_duration_seconds")
                        .record(wait_started.elapsed().as_secs_f64());
                    continue;
                }
                Err(_) => {
                    metrics::counter!("httpgres_pool_acquire_timeouts_total").increment(1);
                    return Err(PoolError::AcquireTimeout);
                }
            }
        }
    }

    async fn try_take_idle(&self, pool: &Arc<IdentityPool>) -> Option<PooledClient> {
        let mut idle = pool.idle.lock().await;
        let before = idle.len();
        let conn = match self.pop_fresh_idle(&mut idle) {
            Some(c) => c,
            None => {
                let after = idle.len();
                let dropped = before.saturating_sub(after);
                if dropped > 0 {
                    self.inner.record_idle_delta(-(dropped as i64));
                    metrics::gauge!(
                        "httpgres_idle_connections",
                        "pool_id" => pool.pool_id.to_string()
                    )
                    .set(after as f64);
                    // Expired idle frees permits — wake waiters to try connect.
                    pool.idle_wait.notify_all();
                }
                return None;
            }
        };
        let after = idle.len();
        let removed = before.saturating_sub(after);
        if removed > 0 {
            self.inner.record_idle_delta(-(removed as i64));
        }
        // removed includes the taken conn; any extra were expired and freed permits.
        if removed > 1 {
            pool.idle_wait.notify_all();
        }
        metrics::gauge!("httpgres_idle_connections", "pool_id" => pool.pool_id.to_string())
            .set(after as f64);
        drop(idle);
        pool.active.fetch_add(1, Ordering::Relaxed);
        self.inner.record_active_delta(1);
        metrics::counter!("httpgres_pool_acquire_total", "result" => "reuse").increment(1);
        Some(PooledClient {
            client: Some(conn.client),
            created_at: conn.created_at,
            pool: Arc::clone(pool),
            manager: Arc::clone(&self.inner),
            pool_permit: Some(conn.pool_permit),
            global: Some(conn.global),
            stmts: conn.stmts,
            session_dirty: false,
            needs_rollback: false,
        })
    }

    fn pop_fresh_idle(&self, idle: &mut Vec<IdleConn>) -> Option<IdleConn> {
        let now = Instant::now();
        while let Some(conn) = idle.pop() {
            let expired = now.duration_since(conn.created_at) > self.inner.config.max_lifetime
                || now.duration_since(conn.last_used) > self.inner.config.idle_timeout;
            if expired || conn.client.is_closed() {
                // Drop conn → releases permits.
                continue;
            }
            return Some(conn);
        }
        None
    }

    async fn try_connect_new(
        &self,
        pool: &Arc<IdentityPool>,
    ) -> Result<Option<PooledClient>, PoolError> {
        let Ok(pool_permit) = pool.semaphore.clone().try_acquire_owned() else {
            return Ok(None);
        };
        let Some(global) = self.inner.budget.try_acquire() else {
            drop(pool_permit);
            return Ok(None);
        };
        let connect_started = Instant::now();
        match self
            .inner
            .connect_with_password(&pool.username, &pool.password, &pool.database)
            .await
        {
            Ok(client) => {
                metrics::histogram!("httpgres_pool_connect_duration_seconds")
                    .record(connect_started.elapsed().as_secs_f64());
                pool.active.fetch_add(1, Ordering::Relaxed);
                self.inner.record_active_delta(1);
                metrics::counter!("httpgres_pool_acquire_total", "result" => "new").increment(1);
                Ok(Some(PooledClient {
                    client: Some(client),
                    created_at: Instant::now(),
                    pool: Arc::clone(pool),
                    manager: Arc::clone(&self.inner),
                    pool_permit: Some(pool_permit),
                    global: Some(global),
                    stmts: StmtLru::new(),
                    session_dirty: false,
                    needs_rollback: false,
                }))
            }
            Err(e) => {
                metrics::histogram!("httpgres_pool_connect_duration_seconds")
                    .record(connect_started.elapsed().as_secs_f64());
                if matches!(e, PoolError::AuthFailed) {
                    self.invalidate_pool(pool).await;
                }
                Err(e)
            }
        }
    }

    async fn get_or_create_pool(
        &self,
        creds: &ParsedCredentials,
    ) -> Result<Arc<IdentityPool>, PoolError> {
        let key = PoolKey {
            database: creds.database.clone(),
            username: creds.username.clone(),
            identity: creds.identity,
        };

        {
            let pools = self.inner.pools.lock().await;
            if let Some(existing) = pools.get(&key) {
                return Ok(Arc::clone(existing));
            }
        }

        // Single-flight auth + pool creation for this identity.
        // Use a process-wide lock per key via temporary insert of a placeholder —
        // simpler: lock auth on a dedicated mutex map. For clarity we lock the
        // pools map briefly then auth outside, then re-check.
        // First: invalidate other identities for same db/user (password rotation).
        self.invalidate_other_identities(creds).await;

        // Authenticate and seed one connection under a single-flight gate keyed
        // by identity. Concurrent creators serialize on pools lock after auth.
        let (client, global) = self.auth_and_reserve(creds).await?;

        let mut pools = self.inner.pools.lock().await;
        if let Some(existing) = pools.get(&key) {
            // Another task created the pool; park our seeded conn into it.
            let pool = Arc::clone(existing);
            drop(pools);
            if let Ok(pool_permit) = pool.semaphore.clone().try_acquire_owned() {
                self.push_idle(
                    &pool,
                    IdleConn {
                        client,
                        created_at: Instant::now(),
                        last_used: Instant::now(),
                        stmts: StmtLru::new(),
                        pool_permit,
                        global,
                    },
                )
                .await;
            } else {
                // Pool is at capacity — drop seeded conn (releases budget).
                drop(client);
                drop(global);
            }
            return Ok(pool);
        }
        if pools.len() >= self.inner.config.max_pools {
            drop(client);
            drop(global);
            return Err(PoolError::TooManyPools);
        }

        let pool_id = self.inner.next_pool_id.fetch_add(1, Ordering::Relaxed);
        let pool = Arc::new(IdentityPool {
            pool_id,
            database: creds.database.clone(),
            username: creds.username.clone(),
            password: creds.password.clone(),
            identity: creds.identity,
            semaphore: Arc::new(Semaphore::new(self.inner.config.max_connections_per_pool)),
            idle: Mutex::new(Vec::new()),
            idle_wait: Arc::new(IdleWait::new()),
            auth_lock: Mutex::new(()),
            last_validated: Mutex::new(Instant::now()),
            active: AtomicU64::new(0),
            pending_acquires: AtomicUsize::new(0),
        });
        let pool_permit = pool
            .semaphore
            .clone()
            .try_acquire_owned()
            .expect("fresh pool has capacity");

        pools.insert(key, Arc::clone(&pool));
        metrics::gauge!("httpgres_pools").set(pools.len() as f64);
        debug!(
            pool_id,
            database = %pool.database,
            user = %pool.username,
            "created identity pool"
        );
        drop(pools);

        self.push_idle(
            &pool,
            IdleConn {
                client,
                created_at: Instant::now(),
                last_used: Instant::now(),
                stmts: StmtLru::new(),
                pool_permit,
                global,
            },
        )
        .await;
        Ok(pool)
    }

    /// Authenticate once and reserve a global budget permit for the seeded connection.
    async fn auth_and_reserve(
        &self,
        creds: &ParsedCredentials,
    ) -> Result<(Client, BudgetPermit), PoolError> {
        // Concurrent first-time auth may race; only one pool is inserted and
        // extra auth connections are seeded into idle (bounded by per-pool max).
        let global = tokio::time::timeout(
            self.inner.config.acquire_timeout,
            self.inner.budget.acquire(),
        )
        .await
        .map_err(|_| PoolError::AcquireTimeout)?;

        match self
            .inner
            .connect_with_password(&creds.username, &creds.password, &creds.database)
            .await
        {
            Ok(c) => Ok((c, global)),
            Err(e) => {
                drop(global);
                Err(e)
            }
        }
    }

    async fn maybe_revalidate(
        &self,
        pool: &Arc<IdentityPool>,
        creds: &ParsedCredentials,
    ) -> Result<(), PoolError> {
        {
            let last = *pool.last_validated.lock().await;
            if last.elapsed() < self.inner.config.revalidate_interval {
                return Ok(());
            }
        }
        let _guard = pool.auth_lock.lock().await;
        {
            let last = *pool.last_validated.lock().await;
            if last.elapsed() < self.inner.config.revalidate_interval {
                return Ok(());
            }
        }
        // Single-flight revalidation: open a throwaway auth connection.
        match self
            .inner
            .connect_with_password(&creds.username, &creds.password, &creds.database)
            .await
        {
            Ok(client) => {
                // Seed into idle if we can take permits; else drop.
                if let Ok(pool_permit) = pool.semaphore.clone().try_acquire_owned() {
                    if let Some(global) = self.inner.budget.try_acquire() {
                        self.push_idle(
                            pool,
                            IdleConn {
                                client,
                                created_at: Instant::now(),
                                last_used: Instant::now(),
                                stmts: StmtLru::new(),
                                pool_permit,
                                global,
                            },
                        )
                        .await;
                    }
                }
                *pool.last_validated.lock().await = Instant::now();
                Ok(())
            }
            Err(PoolError::AuthFailed) => {
                self.invalidate_pool(pool).await;
                Err(PoolError::AuthFailed)
            }
            Err(e) => Err(e),
        }
    }

    async fn invalidate_other_identities(&self, creds: &ParsedCredentials) {
        let user_db = UserDbKey {
            database: creds.database.clone(),
            username: creds.username.clone(),
        };
        let mut pools = self.inner.pools.lock().await;
        let stale_keys: Vec<PoolKey> = pools
            .keys()
            .filter(|k| {
                k.database == user_db.database
                    && k.username == user_db.username
                    && k.identity != creds.identity
            })
            .cloned()
            .collect();
        for key in stale_keys {
            if let Some(pool) = pools.remove(&key) {
                debug!(
                    pool_id = pool.pool_id,
                    "invalidating pool after password rotation"
                );
                // Drain idle (releases permits). Active checkouts finish naturally
                // and will fail recycle into a removed pool entry — recycle still
                // works on the Arc IdentityPool even if unmapped.
                let mut idle = pool.idle.lock().await;
                let cleared = idle.len();
                idle.clear();
                if cleared > 0 {
                    self.inner.record_idle_delta(-(cleared as i64));
                    metrics::gauge!(
                        "httpgres_idle_connections",
                        "pool_id" => pool.pool_id.to_string()
                    )
                    .set(0.0);
                }
                // Eviction: do not strand waiters (notify_all, not notify_one).
                pool.idle_wait.notify_all();
                metrics::counter!("httpgres_pool_rotation_invalidations_total").increment(1);
            }
        }
        metrics::gauge!("httpgres_pools").set(pools.len() as f64);
    }

    async fn invalidate_pool(&self, pool: &Arc<IdentityPool>) {
        let mut pools = self.inner.pools.lock().await;
        pools.retain(|_, p| p.pool_id != pool.pool_id);
        let mut idle = pool.idle.lock().await;
        let cleared = idle.len();
        idle.clear();
        if cleared > 0 {
            self.inner.record_idle_delta(-(cleared as i64));
            metrics::gauge!(
                "httpgres_idle_connections",
                "pool_id" => pool.pool_id.to_string()
            )
            .set(0.0);
        }
        pool.idle_wait.notify_all();
        metrics::gauge!("httpgres_pools").set(pools.len() as f64);
        metrics::counter!("httpgres_pool_auth_invalidations_total").increment(1);
    }

    async fn push_idle(&self, pool: &Arc<IdentityPool>, conn: IdleConn) {
        let mut idle = pool.idle.lock().await;
        idle.push(conn);
        let len = idle.len();
        metrics::gauge!("httpgres_idle_connections", "pool_id" => pool.pool_id.to_string())
            .set(len as f64);
        drop(idle);
        self.inner.record_idle_delta(1);
        // Single connection returned: wake one FIFO waiter (not a broadcast).
        pool.idle_wait.notify_one();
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

    /// Drop idle connections past idle timeout or max lifetime, and remove empty
    /// inactive identity pools.
    /// Returns the number of connections removed.
    pub async fn cleanup_idle(&self) -> usize {
        let mut pools = self.inner.pools.lock().await;
        let now = Instant::now();
        let mut removed = 0usize;
        let mut empty_keys = Vec::new();

        for (key, pool) in pools.iter() {
            let mut idle = pool.idle.lock().await;
            let before = idle.len();
            idle.retain(|conn| {
                let expired = now.duration_since(conn.created_at) > self.inner.config.max_lifetime
                    || now.duration_since(conn.last_used) > self.inner.config.idle_timeout
                    || conn.client.is_closed();
                !expired
            });
            let dropped = before.saturating_sub(idle.len());
            removed += dropped;
            metrics::gauge!("httpgres_idle_connections", "pool_id" => pool.pool_id.to_string())
                .set(idle.len() as f64);
            if dropped > 0 {
                self.inner.record_idle_delta(-(dropped as i64));
                // Multiple slots may free → wake all waiters to retry connect.
                pool.idle_wait.notify_all();
            }
            let inactive = idle.is_empty() && pool.active.load(Ordering::Relaxed) == 0;
            if inactive {
                empty_keys.push(key.clone());
            }
        }

        for key in empty_keys {
            pools.remove(&key);
            metrics::counter!("httpgres_pool_evictions_total").increment(1);
        }
        metrics::gauge!("httpgres_pools").set(pools.len() as f64);
        removed
    }
}

impl PoolManagerInner {
    #[allow(clippy::too_many_arguments)]
    async fn recycle(
        self: Arc<Self>,
        pool: Arc<IdentityPool>,
        client: Client,
        created_at: Instant,
        pool_permit: OwnedSemaphorePermit,
        global: BudgetPermit,
        mut stmts: StmtLru,
        dirty: bool,
        needs_rollback: bool,
    ) {
        if client.is_closed() {
            // Permit freed without idle push: wake all so waiters can connect.
            pool.idle_wait.notify_all();
            return;
        }
        let now = Instant::now();
        if now.duration_since(created_at) > self.config.max_lifetime {
            pool.idle_wait.notify_all();
            return;
        }

        // Always ROLLBACK on recycle. Do not trust SQL-keyword heuristics to skip
        // it: functions/procs, aborted txns, cancel, and indirect state can leave
        // an open or aborted transaction that a "clean" SELECT path would miss.
        // `needs_rollback` remains for metrics / callers that mark uncertainty;
        // DISCARD ALL stays reserved for dirty sessions so prepared-statement
        // caches survive the common HTTP SELECT/DML path.
        //
        // Full path: ROLLBACK then DISCARD ALL as separate exchanges — never
        // DISCARD inside an open transaction. Light path: combine ROLLBACK +
        // advisory unlock into one batch_execute to save a round-trip.
        let _ = needs_rollback;
        let recycle_started = Instant::now();

        if dirty {
            if let Err(e) = client.batch_execute("ROLLBACK").await {
                debug!(error = %e, "rollback before recycle failed");
                pool.idle_wait.notify_all();
                return;
            }
            metrics::counter!("httpgres_pool_recycle_total", "mode" => "full").increment(1);
            if let Err(e) = client.batch_execute("DISCARD ALL").await {
                debug!(error = %e, "discard all failed; dropping connection");
                pool.idle_wait.notify_all();
                return;
            }
            stmts.clear();
            let timeout_ms = self.config.statement_timeout.as_millis() as i64;
            if let Err(e) = client
                .batch_execute(&format!(
                    "SET statement_timeout = {timeout_ms}; SET idle_in_transaction_session_timeout = {timeout_ms}; SET application_name = '{}'",
                    escape_literal(&self.upstream.application_name)
                ))
                .await
            {
                debug!(error = %e, "failed to restore session after discard");
                pool.idle_wait.notify_all();
                return;
            }
            metrics::histogram!(
                "httpgres_connection_recycle_duration_seconds",
                "mode" => "full"
            )
            .record(recycle_started.elapsed().as_secs_f64());
        } else {
            // Light recycle keeps the prepared-statement cache, but session
            // advisory locks survive ROLLBACK and are invisible when taken via
            // user functions. HTTP checkouts must not leak them across requests.
            // Schema-qualify unlock so search_path cannot redirect it.
            if let Err(e) = client
                .batch_execute("ROLLBACK; SELECT pg_catalog.pg_advisory_unlock_all();")
                .await
            {
                debug!(error = %e, "light recycle rollback/unlock failed");
                pool.idle_wait.notify_all();
                return;
            }
            metrics::counter!("httpgres_pool_recycle_total", "mode" => "light").increment(1);
            metrics::histogram!(
                "httpgres_connection_recycle_duration_seconds",
                "mode" => "light"
            )
            .record(recycle_started.elapsed().as_secs_f64());
        }

        let mut idle = pool.idle.lock().await;
        idle.push(IdleConn {
            client,
            created_at,
            last_used: Instant::now(),
            stmts,
            pool_permit,
            global,
        });
        let len = idle.len();
        metrics::gauge!("httpgres_idle_connections", "pool_id" => pool.pool_id.to_string())
            .set(len as f64);
        drop(idle);
        self.record_idle_delta(1);
        // Single recycled connection → one FIFO waiter.
        pool.idle_wait.notify_one();
    }

    async fn connect_with_password(
        &self,
        username: &str,
        password: &str,
        database: &str,
    ) -> Result<Client, PoolError> {
        let mut cfg = Config::new();
        cfg.host(&self.upstream.host);
        cfg.port(self.upstream.port);
        cfg.user(username);
        cfg.password(password);
        cfg.dbname(database);
        cfg.application_name(&self.upstream.application_name);
        cfg.connect_timeout(self.upstream.connect_timeout);

        let client = match &self.upstream.tls {
            UpstreamTls::Disable => {
                cfg.ssl_mode(tokio_postgres::config::SslMode::Disable);
                let (client, connection) =
                    timed_connect(cfg.connect(NoTls), self.upstream.connect_timeout).await?;
                tokio::spawn(async move {
                    if let Err(e) = connection.await {
                        warn!(error = %e, "postgres connection closed");
                    }
                });
                client
            }
            UpstreamTls::Rustls(tls) => {
                cfg.ssl_mode(tokio_postgres::config::SslMode::Require);
                let (client, connection) =
                    timed_connect(cfg.connect(tls.clone()), self.upstream.connect_timeout).await?;
                tokio::spawn(async move {
                    if let Err(e) = connection.await {
                        warn!(error = %e, "postgres connection closed");
                    }
                });
                client
            }
        };

        let timeout_ms = self.config.statement_timeout.as_millis() as i64;
        client
            .batch_execute(&format!(
                "SET statement_timeout = {timeout_ms}; SET idle_in_transaction_session_timeout = {timeout_ms}"
            ))
            .await
            .map_err(PoolError::SessionSetup)?;

        Ok(client)
    }
}

async fn timed_connect<F, C>(connect: F, timeout: Duration) -> Result<(Client, C), PoolError>
where
    F: std::future::Future<Output = Result<(Client, C), tokio_postgres::Error>>,
{
    match tokio::time::timeout(timeout, connect).await {
        Ok(Ok(pair)) => Ok(pair),
        Ok(Err(e)) => {
            if is_auth_error(&e) {
                metrics::counter!("httpgres_auth_failures_total").increment(1);
                Err(PoolError::AuthFailed)
            } else {
                Err(PoolError::Connect(e))
            }
        }
        Err(_) => Err(PoolError::AcquireTimeout),
    }
}

fn escape_literal(s: &str) -> String {
    s.replace('\'', "''")
}

fn is_auth_error(err: &tokio_postgres::Error) -> bool {
    if let Some(db) = err.as_db_error() {
        let code = db.code().code();
        return code == "28P01" || code == "28000" || code == "3D000";
    }
    let msg = err.to_string().to_lowercase();
    msg.contains("password") || msg.contains("authentication") || msg.contains("does not exist")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_tracks_held() {
        let b = ConnectionBudget::new(2);
        let p1 = b.try_acquire().unwrap();
        let p2 = b.try_acquire().unwrap();
        assert!(b.try_acquire().is_none());
        assert_eq!(b.held(), 2);
        drop(p1);
        assert_eq!(b.held(), 1);
        let p3 = b.try_acquire().unwrap();
        drop(p2);
        drop(p3);
        assert_eq!(b.held(), 0);
    }
}
