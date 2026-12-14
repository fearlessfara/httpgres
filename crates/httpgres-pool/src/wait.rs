//! Fair idle-connection wake coordination.
//!
//! Uses Tokio [`Notify`] with the race-free registration pattern:
//! create `Notified`, call [`Notified::enable`] (register for `notify_one`),
//! then re-check the idle resource before awaiting.
//!
//! Wake policy:
//! - Single idle return → [`Notify::notify_one`] (FIFO, avoids broadcast).
//! - Multi-slot free / eviction / shutdown / closed drop without idle push →
//!   [`Notify::notify_waiters`] (all waiters must re-evaluate connect capacity).
//! - Waiter cancel/timeout without acquire → `notify_one` relay so a
//!   woken-then-cancelled waiter cannot strand an idle connection.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::futures::Notified;
use tokio::sync::Notify;

#[cfg(test)]
use std::future::Future;
#[cfg(test)]
use std::pin::pin;
#[cfg(test)]
use std::time::Duration;

/// Per-pool fair wait gate.
#[derive(Debug, Default)]
pub(crate) struct IdleWait {
    notify: Notify,
    /// Acquires currently registered in the wait path for this pool.
    waiters: AtomicUsize,
}

impl IdleWait {
    pub(crate) fn new() -> Self {
        Self {
            notify: Notify::new(),
            waiters: AtomicUsize::new(0),
        }
    }

    pub(crate) fn waiter_count(&self) -> usize {
        self.waiters.load(Ordering::Acquire)
    }

    /// True when at least one acquire is in the wait path (fairness gate).
    pub(crate) fn has_waiters(&self) -> bool {
        self.waiter_count() > 0
    }

    /// Wake the oldest registered waiter (single connection returned to idle).
    pub(crate) fn notify_one(&self) {
        self.notify.notify_one();
    }

    /// Wake every waiter (capacity may have changed for all of them).
    pub(crate) fn notify_all(&self) {
        self.notify.notify_waiters();
    }

    /// Create a [`Notified`] future for race-free registration (`enable` then recheck).
    pub(crate) fn notified(&self) -> Notified<'_> {
        self.notify.notified()
    }

    /// Enter the wait path: increments waiter count and returns a guard that
    /// relays `notify_one` on cancel/timeout if acquire did not succeed.
    pub(crate) fn begin_wait(self: &Arc<Self>) -> WaitGuard {
        self.waiters.fetch_add(1, Ordering::AcqRel);
        WaitGuard {
            wait: Arc::clone(self),
            acquired: false,
        }
    }

}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitResult {
    /// `recheck` succeeded after registration (caller should use the resource).
    Ready,
    /// Woken by notify; caller should loop and try again.
    Notified,
    /// Deadline elapsed while waiting.
    Timeout,
}

#[cfg(test)]
impl IdleWait {
    /// Race-free wait until notified or `timeout` elapses (test harness).
    async fn wait_for<F, Fut>(&self, timeout: Duration, mut recheck: F) -> WaitResult
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = bool>,
    {
        let mut notified = pin!(self.notify.notified());
        let _ = notified.as_mut().enable();
        if recheck().await {
            return WaitResult::Ready;
        }
        match tokio::time::timeout(timeout, notified.as_mut()).await {
            Ok(()) => WaitResult::Notified,
            Err(_) => WaitResult::Timeout,
        }
    }
}

/// RAII waiter registration. On drop without [`WaitGuard::mark_acquired`],
/// relays `notify_one` so cancelled handoffs cannot strand idle connections.
pub(crate) struct WaitGuard {
    wait: Arc<IdleWait>,
    acquired: bool,
}

impl WaitGuard {
    pub(crate) fn mark_acquired(&mut self) {
        self.acquired = true;
    }
}

impl Drop for WaitGuard {
    fn drop(&mut self) {
        self.wait.waiters.fetch_sub(1, Ordering::AcqRel);
        if !self.acquired {
            // Cancel / timeout / early leave: wake the next FIFO waiter in case
            // we consumed a notify_one wake without taking the idle connection.
            self.wait.notify_one();
            metrics::counter!("httpgres_pool_waiter_cancellations_total").increment(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;

    /// Mini pool: Vec idle queue + IdleWait, mirroring manager acquire/release.
    struct FakePool {
        idle: Mutex<Vec<u32>>,
        wait: Arc<IdleWait>,
        max_pending: usize,
        pending: AtomicUsize,
    }

    impl FakePool {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                idle: Mutex::new(Vec::new()),
                wait: Arc::new(IdleWait::new()),
                max_pending: 0,
                pending: AtomicUsize::new(0),
            })
        }

        fn with_max_pending(max_pending: usize) -> Arc<Self> {
            Arc::new(Self {
                idle: Mutex::new(Vec::new()),
                wait: Arc::new(IdleWait::new()),
                max_pending,
                pending: AtomicUsize::new(0),
            })
        }

        fn push_idle(&self, id: u32) {
            self.idle.lock().unwrap().push(id);
            self.wait.notify_one();
        }

        fn try_take(&self) -> Option<u32> {
            self.idle.lock().unwrap().pop()
        }

        fn try_admit(&self) -> Result<(), ()> {
            if self.max_pending == 0 {
                return Ok(());
            }
            let prev = self.pending.fetch_add(1, Ordering::AcqRel);
            if prev >= self.max_pending {
                self.pending.fetch_sub(1, Ordering::AcqRel);
                return Err(());
            }
            Ok(())
        }

        fn release_admit(&self) {
            if self.max_pending > 0 {
                self.pending.fetch_sub(1, Ordering::AcqRel);
            }
        }

        async fn acquire(self: &Arc<Self>, timeout: Duration) -> Result<u32, &'static str> {
            loop {
                // Fairness: when waiters exist, new arrivals must queue.
                if !self.wait.has_waiters() {
                    if let Some(id) = self.try_take() {
                        return Ok(id);
                    }
                }

                self.try_admit().map_err(|_| "overloaded")?;
                struct Admit<'a>(&'a FakePool);
                impl Drop for Admit<'_> {
                    fn drop(&mut self) {
                        self.0.release_admit();
                    }
                }
                let _admit = Admit(self);

                let mut guard = self.wait.begin_wait();
                loop {
                    let taken = Mutex::new(None);
                    let wr = self
                        .wait
                        .wait_for(timeout, || async {
                            if let Some(id) = self.try_take() {
                                *taken.lock().unwrap() = Some(id);
                                true
                            } else {
                                false
                            }
                        })
                        .await;

                    match wr {
                        WaitResult::Ready => {
                            guard.mark_acquired();
                            return Ok(taken.lock().unwrap().take().expect("Ready"));
                        }
                        WaitResult::Notified => {
                            if let Some(id) = self.try_take() {
                                guard.mark_acquired();
                                return Ok(id);
                            }
                            // Same WaitGuard session; re-register Notified.
                            continue;
                        }
                        WaitResult::Timeout => return Err("timeout"),
                    }
                }
            }
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn return_before_register_is_observed() {
        let pool = FakePool::new();
        pool.push_idle(1);

        let got = tokio::time::timeout(
            Duration::from_secs(1),
            pool.acquire(Duration::from_secs(1)),
        )
        .await
        .expect("join")
        .expect("acquire");
        assert_eq!(got, 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn return_between_empty_check_and_register() {
        let pool = FakePool::new();
        let pool2 = Arc::clone(&pool);
        let started = Arc::new(tokio::sync::Barrier::new(2));
        let b1 = Arc::clone(&started);
        let b2 = Arc::clone(&started);

        let waiter = tokio::spawn(async move {
            b1.wait().await;
            tokio::task::yield_now().await;
            pool2.acquire(Duration::from_secs(2)).await
        });

        b2.wait().await;
        pool.push_idle(42);

        let got = waiter.await.unwrap().unwrap();
        assert_eq!(got, 42);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancel_during_wait_does_not_lose_connection() {
        let pool = FakePool::new();
        let pool_w = Arc::clone(&pool);

        let waiter = tokio::spawn(async move { pool_w.acquire(Duration::from_secs(5)).await });

        for _ in 0..20 {
            if pool.wait.has_waiters() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(pool.wait.has_waiters(), "waiter should be registered");

        waiter.abort();
        let _ = waiter.await;

        pool.push_idle(7);
        let got = pool
            .acquire(Duration::from_secs(1))
            .await
            .expect("connection available after cancel");
        assert_eq!(got, 7);
        assert_eq!(pool.wait.waiter_count(), 0);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn woken_cancel_relays_to_next_waiter() {
        let pool = FakePool::new();
        let p1 = Arc::clone(&pool);
        let p2 = Arc::clone(&pool);

        let first = tokio::spawn(async move { p1.acquire(Duration::from_secs(5)).await });
        for _ in 0..20 {
            if pool.wait.has_waiters() {
                break;
            }
            tokio::task::yield_now().await;
        }

        let second = tokio::spawn(async move { p2.acquire(Duration::from_secs(5)).await });
        for _ in 0..20 {
            if pool.wait.waiter_count() >= 2 {
                break;
            }
            tokio::task::yield_now().await;
        }

        pool.wait.notify_one();
        tokio::task::yield_now().await;
        first.abort();
        let _ = first.await;

        pool.push_idle(99);
        let got = tokio::time::timeout(Duration::from_secs(2), second)
            .await
            .expect("second should finish")
            .expect("join")
            .expect("acquire");
        assert_eq!(got, 99);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn timeout_does_not_consume_later_connection() {
        let pool = FakePool::new();
        let pool_w = Arc::clone(&pool);

        let err = pool_w
            .acquire(Duration::from_millis(20))
            .await
            .expect_err("should time out");
        assert_eq!(err, "timeout");

        pool.push_idle(3);
        let got = pool.acquire(Duration::from_secs(1)).await.unwrap();
        assert_eq!(got, 3);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn pool_size_one_many_waiters_fifo() {
        let pool = FakePool::new();
        pool.push_idle(1);

        let held = pool.acquire(Duration::from_secs(1)).await.unwrap();
        assert_eq!(held, 1);

        let order = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for i in 0..8u32 {
            let p = Arc::clone(&pool);
            let order = Arc::clone(&order);
            handles.push(tokio::spawn(async move {
                let id = p.acquire(Duration::from_secs(5)).await.unwrap();
                order.lock().unwrap().push(i);
                p.push_idle(id);
            }));
            tokio::task::yield_now().await;
        }

        for _ in 0..50 {
            if pool.wait.waiter_count() >= 8 {
                break;
            }
            tokio::task::yield_now().await;
        }
        pool.push_idle(held);

        for h in handles {
            h.await.unwrap();
        }
        let seen = order.lock().unwrap().clone();
        assert_eq!(seen, (0..8).collect::<Vec<_>>());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bounded_admission_rejects_overflow() {
        let pool = FakePool::with_max_pending(1);
        let p1 = Arc::clone(&pool);
        let p2 = Arc::clone(&pool);

        let blocked = tokio::spawn(async move { p1.acquire(Duration::from_secs(5)).await });
        for _ in 0..30 {
            if pool.wait.has_waiters() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(pool.wait.has_waiters());

        let rejected = p2.acquire(Duration::from_millis(50)).await;
        assert_eq!(rejected, Err("overloaded"));

        pool.push_idle(1);
        assert_eq!(blocked.await.unwrap().unwrap(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn notify_one_serves_many_waiters_sequentially() {
        let pool = FakePool::new();
        let served = Arc::new(AtomicBool::new(false));
        let mut handles = Vec::new();
        for _ in 0..16 {
            let p = Arc::clone(&pool);
            let served = Arc::clone(&served);
            handles.push(tokio::spawn(async move {
                let id = p.acquire(Duration::from_secs(5)).await.unwrap();
                served.store(true, Ordering::Release);
                p.push_idle(id);
            }));
        }
        for _ in 0..50 {
            if pool.wait.waiter_count() >= 16 {
                break;
            }
            tokio::task::yield_now().await;
        }
        pool.push_idle(1);
        for h in handles {
            h.await.unwrap();
        }
        assert!(served.load(Ordering::Acquire));
        assert!(pool.idle.lock().unwrap().len() <= 1);
    }
}
