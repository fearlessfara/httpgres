//! Request rate limits (global / per-IP / per-identity) and concurrent auth bound.
//!
//! Distinct from [`crate::auth_limit::AuthAbuseLimiter`] (failure lockout). These
//! gates apply to accepted traffic before Postgres auth / SQL execution.
//! Limits of `0` disable that dimension (back-compat default).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Debug, Clone)]
pub struct RateLimitConfig {
    /// Max requests per window across the process (`0` = unlimited).
    pub global_rps: u32,
    /// Max requests per client IP per window (`0` = unlimited).
    pub per_ip_rps: u32,
    /// Max requests per Postgres username per window (`0` = unlimited).
    pub per_identity_rps: u32,
    pub window: Duration,
    pub max_keys: usize,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            global_rps: 0,
            per_ip_rps: 0,
            per_identity_rps: 0,
            window: Duration::from_secs(1),
            max_keys: 10_000,
        }
    }
}

#[derive(Debug)]
struct WindowCounter {
    count: u32,
    window_start: Instant,
    last_touch: Instant,
}

impl WindowCounter {
    fn allow(&mut self, limit: u32, window: Duration, now: Instant) -> bool {
        if limit == 0 {
            return true;
        }
        if now.duration_since(self.window_start) >= window {
            self.window_start = now;
            self.count = 0;
        }
        self.last_touch = now;
        if self.count >= limit {
            return false;
        }
        self.count += 1;
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RateLimitDecision {
    Allow,
    Limited { retry_after_secs: u64 },
}

/// Sliding fixed-window rate limiter for SQL / WS admission.
pub struct RateLimiter {
    cfg: RateLimitConfig,
    global: Mutex<WindowCounter>,
    by_ip: Mutex<HashMap<String, WindowCounter>>,
    by_identity: Mutex<HashMap<String, WindowCounter>>,
}

impl RateLimiter {
    pub fn new(cfg: RateLimitConfig) -> Self {
        let now = Instant::now();
        Self {
            cfg,
            global: Mutex::new(WindowCounter {
                count: 0,
                window_start: now,
                last_touch: now,
            }),
            by_ip: Mutex::new(HashMap::new()),
            by_identity: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, ip: &str, identity: Option<&str>) -> RateLimitDecision {
        let now = Instant::now();
        let retry = self.cfg.window.as_secs().max(1);

        {
            let mut g = self.global.lock().expect("rate limiter lock");
            if !g.allow(self.cfg.global_rps, self.cfg.window, now) {
                metrics::counter!("httpgres_rate_limited_total", "scope" => "global").increment(1);
                return RateLimitDecision::Limited {
                    retry_after_secs: retry,
                };
            }
        }

        if self.cfg.per_ip_rps > 0 {
            let mut map = self.by_ip.lock().expect("rate limiter lock");
            Self::evict_if_needed(&mut map, self.cfg.max_keys, now, self.cfg.window);
            let entry = map.entry(ip.to_string()).or_insert_with(|| WindowCounter {
                count: 0,
                window_start: now,
                last_touch: now,
            });
            if !entry.allow(self.cfg.per_ip_rps, self.cfg.window, now) {
                metrics::counter!("httpgres_rate_limited_total", "scope" => "ip").increment(1);
                return RateLimitDecision::Limited {
                    retry_after_secs: retry,
                };
            }
        }

        if self.cfg.per_identity_rps > 0 {
            if let Some(id) = identity {
                let mut map = self.by_identity.lock().expect("rate limiter lock");
                Self::evict_if_needed(&mut map, self.cfg.max_keys, now, self.cfg.window);
                let entry = map.entry(id.to_string()).or_insert_with(|| WindowCounter {
                    count: 0,
                    window_start: now,
                    last_touch: now,
                });
                if !entry.allow(self.cfg.per_identity_rps, self.cfg.window, now) {
                    metrics::counter!("httpgres_rate_limited_total", "scope" => "identity")
                        .increment(1);
                    return RateLimitDecision::Limited {
                        retry_after_secs: retry,
                    };
                }
            }
        }

        RateLimitDecision::Allow
    }

    fn evict_if_needed(
        map: &mut HashMap<String, WindowCounter>,
        max_keys: usize,
        now: Instant,
        window: Duration,
    ) {
        if map.len() < max_keys {
            return;
        }
        map.retain(|_, v| now.duration_since(v.last_touch) < window * 2);
        if map.len() < max_keys {
            return;
        }
        if let Some(oldest) = map
            .iter()
            .min_by_key(|(_, v)| v.last_touch)
            .map(|(k, _)| k.clone())
        {
            map.remove(&oldest);
        }
    }
}

/// Caps concurrent Postgres authentication / first-connect attempts.
pub struct AuthConcurrencyGate {
    sem: std::sync::Arc<Semaphore>,
}

impl AuthConcurrencyGate {
    pub fn new(max_concurrent: usize) -> Self {
        let n = max_concurrent.max(1);
        Self {
            sem: std::sync::Arc::new(Semaphore::new(n)),
        }
    }

    pub fn try_acquire(&self) -> Result<OwnedSemaphorePermit, ()> {
        self.sem.clone().try_acquire_owned().map_err(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_limit_trips() {
        let lim = RateLimiter::new(RateLimitConfig {
            global_rps: 2,
            per_ip_rps: 0,
            per_identity_rps: 0,
            window: Duration::from_secs(60),
            max_keys: 100,
        });
        assert_eq!(lim.check("1.1.1.1", None), RateLimitDecision::Allow);
        assert_eq!(lim.check("1.1.1.1", None), RateLimitDecision::Allow);
        assert!(matches!(
            lim.check("1.1.1.1", None),
            RateLimitDecision::Limited { .. }
        ));
    }

    #[test]
    fn per_ip_independent() {
        let lim = RateLimiter::new(RateLimitConfig {
            global_rps: 0,
            per_ip_rps: 1,
            per_identity_rps: 0,
            window: Duration::from_secs(60),
            max_keys: 100,
        });
        assert_eq!(lim.check("1.1.1.1", None), RateLimitDecision::Allow);
        assert!(matches!(
            lim.check("1.1.1.1", None),
            RateLimitDecision::Limited { .. }
        ));
        assert_eq!(lim.check("2.2.2.2", None), RateLimitDecision::Allow);
    }

    #[test]
    fn auth_concurrency_bound() {
        let gate = AuthConcurrencyGate::new(1);
        let a = gate.try_acquire().unwrap();
        assert!(gate.try_acquire().is_err());
        drop(a);
        assert!(gate.try_acquire().is_ok());
    }
}
