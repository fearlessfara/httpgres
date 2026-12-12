//! Authentication abuse controls: rate limiting and brute-force lockout.
//!
//! Keys are `(client_ip, username)` — never passwords. Failure metadata is
//! bounded to prevent unbounded memory growth. Secrets must never be logged.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tracing::warn;

#[derive(Debug, Clone)]
pub struct AuthLimitConfig {
    pub max_failures: u32,
    pub window: Duration,
    pub lockout: Duration,
    pub max_keys: usize,
}

impl Default for AuthLimitConfig {
    fn default() -> Self {
        Self {
            max_failures: 10,
            window: Duration::from_secs(60),
            lockout: Duration::from_secs(60),
            max_keys: 10_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct AbuseKey {
    ip: String,
    username: String,
}

#[derive(Debug)]
struct Bucket {
    failures: Vec<Instant>,
    locked_until: Option<Instant>,
    last_touch: Instant,
}

/// Bounded in-memory auth abuse tracker.
pub struct AuthAbuseLimiter {
    cfg: AuthLimitConfig,
    inner: Mutex<HashMap<AbuseKey, Bucket>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthCheck {
    Allow,
    Locked { retry_after_secs: u64 },
}

impl AuthAbuseLimiter {
    pub fn new(cfg: AuthLimitConfig) -> Self {
        Self {
            cfg,
            inner: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, ip: &str, username: &str) -> AuthCheck {
        let key = AbuseKey {
            ip: ip.to_string(),
            username: username.to_string(),
        };
        let now = Instant::now();
        let mut map = self.inner.lock().expect("auth limiter lock");
        if let Some(bucket) = map.get_mut(&key) {
            bucket.last_touch = now;
            if let Some(until) = bucket.locked_until {
                if until > now {
                    let secs = until.saturating_duration_since(now).as_secs().max(1);
                    return AuthCheck::Locked {
                        retry_after_secs: secs,
                    };
                }
                bucket.locked_until = None;
            }
        }
        AuthCheck::Allow
    }

    /// Record an authentication failure. Returns whether the key is now locked.
    pub fn record_failure(&self, ip: &str, username: &str) -> AuthCheck {
        let key = AbuseKey {
            ip: ip.to_string(),
            username: username.to_string(),
        };
        let now = Instant::now();
        let mut map = self.inner.lock().expect("auth limiter lock");
        self.evict_if_needed(&mut map, now);

        let bucket = map.entry(key.clone()).or_insert_with(|| Bucket {
            failures: Vec::new(),
            locked_until: None,
            last_touch: now,
        });
        bucket.last_touch = now;
        bucket
            .failures
            .retain(|t| now.duration_since(*t) <= self.cfg.window);
        bucket.failures.push(now);

        if bucket.failures.len() as u32 >= self.cfg.max_failures {
            bucket.locked_until = Some(now + self.cfg.lockout);
            metrics::counter!("httpgres_auth_lockouts_total").increment(1);
            // Never log passwords or connection strings — username + ip only.
            warn!(
                client_ip = %key.ip,
                user = %key.username,
                failures = bucket.failures.len(),
                lockout_secs = self.cfg.lockout.as_secs(),
                "auth abuse lockout"
            );
            return AuthCheck::Locked {
                retry_after_secs: self.cfg.lockout.as_secs().max(1),
            };
        }

        metrics::counter!("httpgres_auth_failures_total", "source" => "limiter").increment(1);
        AuthCheck::Allow
    }

    pub fn record_success(&self, ip: &str, username: &str) {
        let key = AbuseKey {
            ip: ip.to_string(),
            username: username.to_string(),
        };
        let mut map = self.inner.lock().expect("auth limiter lock");
        map.remove(&key);
    }

    fn evict_if_needed(&self, map: &mut HashMap<AbuseKey, Bucket>, now: Instant) {
        if map.len() < self.cfg.max_keys {
            return;
        }
        // Drop expired lockouts and stale windows first.
        map.retain(|_, b| {
            let locked = b.locked_until.map(|u| u > now).unwrap_or(false);
            let recent = b
                .failures
                .iter()
                .any(|t| now.duration_since(*t) <= self.cfg.window);
            locked
                || recent
                || now.duration_since(b.last_touch) <= self.cfg.window + self.cfg.lockout
        });
        if map.len() < self.cfg.max_keys {
            return;
        }
        // Evict least-recently-touched entries until under cap.
        let mut entries: Vec<(AbuseKey, Instant)> =
            map.iter().map(|(k, b)| (k.clone(), b.last_touch)).collect();
        entries.sort_by_key(|(_, t)| *t);
        let remove_n = map
            .len()
            .saturating_sub(self.cfg.max_keys.saturating_sub(1));
        for (k, _) in entries.into_iter().take(remove_n) {
            map.remove(&k);
        }
    }
}

/// Prefer peer address; optionally honour forwarded headers behind a trusted proxy.
pub fn client_ip_from_headers(
    peer: Option<IpAddr>,
    trust_forwarded: bool,
    forwarded_for: Option<&str>,
    real_ip: Option<&str>,
) -> String {
    if trust_forwarded {
        if let Some(xff) = forwarded_for {
            if let Some(first) = xff.split(',').next() {
                let trimmed = first.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        if let Some(rip) = real_ip {
            let trimmed = rip.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    peer.map(|ip| ip.to_string())
        .unwrap_or_else(|| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockout_after_threshold() {
        let limiter = AuthAbuseLimiter::new(AuthLimitConfig {
            max_failures: 3,
            window: Duration::from_secs(60),
            lockout: Duration::from_secs(30),
            max_keys: 100,
        });
        assert_eq!(limiter.check("1.1.1.1", "alice"), AuthCheck::Allow);
        assert_eq!(limiter.record_failure("1.1.1.1", "alice"), AuthCheck::Allow);
        assert_eq!(limiter.record_failure("1.1.1.1", "alice"), AuthCheck::Allow);
        match limiter.record_failure("1.1.1.1", "alice") {
            AuthCheck::Locked { retry_after_secs } => assert!(retry_after_secs >= 1),
            other => panic!("expected lockout, got {other:?}"),
        }
        assert!(matches!(
            limiter.check("1.1.1.1", "alice"),
            AuthCheck::Locked { .. }
        ));
        // Different user is independent.
        assert_eq!(limiter.check("1.1.1.1", "bob"), AuthCheck::Allow);
    }

    #[test]
    fn success_clears_failures() {
        let limiter = AuthAbuseLimiter::new(AuthLimitConfig {
            max_failures: 2,
            window: Duration::from_secs(60),
            lockout: Duration::from_secs(30),
            max_keys: 100,
        });
        limiter.record_failure("10.0.0.1", "alice");
        limiter.record_success("10.0.0.1", "alice");
        assert_eq!(limiter.check("10.0.0.1", "alice"), AuthCheck::Allow);
        assert_eq!(
            limiter.record_failure("10.0.0.1", "alice"),
            AuthCheck::Allow
        );
    }

    #[test]
    fn forwarded_ip_only_when_trusted() {
        let peer: IpAddr = "10.0.0.5".parse().unwrap();
        assert_eq!(
            client_ip_from_headers(Some(peer), false, Some("9.9.9.9"), None),
            "10.0.0.5"
        );
        assert_eq!(
            client_ip_from_headers(Some(peer), true, Some("9.9.9.9, 8.8.8.8"), None),
            "9.9.9.9"
        );
    }
}
