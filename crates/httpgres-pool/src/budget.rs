//! Shared upstream connection budget for HTTP pools and WebSocket pins.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Hard cap on physical upstream PostgreSQL connections process-wide.
///
/// Idle pooled connections and active WebSocket pins both hold a permit for
/// their full lifetime so `max` is a real physical limit, not just a checkout
/// concurrency cap.
#[derive(Clone, Debug)]
pub struct ConnectionBudget {
    sem: Arc<Semaphore>,
    max: usize,
    held: Arc<AtomicUsize>,
}

impl ConnectionBudget {
    pub fn new(max: usize) -> Self {
        let max = max.max(1);
        Self {
            sem: Arc::new(Semaphore::new(max)),
            max,
            held: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn max(&self) -> usize {
        self.max
    }

    pub fn held(&self) -> usize {
        self.held.load(Ordering::Relaxed)
    }

    pub fn available(&self) -> usize {
        self.sem.available_permits()
    }

    pub fn try_acquire(&self) -> Option<BudgetPermit> {
        let permit = self.sem.clone().try_acquire_owned().ok()?;
        self.held.fetch_add(1, Ordering::Relaxed);
        metrics::gauge!("httpgres_upstream_connections").set(self.held() as f64);
        Some(BudgetPermit {
            permit: Some(permit),
            held: Arc::clone(&self.held),
        })
    }

    pub async fn acquire(&self) -> BudgetPermit {
        let permit = self
            .sem
            .clone()
            .acquire_owned()
            .await
            .expect("connection budget semaphore open");
        self.held.fetch_add(1, Ordering::Relaxed);
        metrics::gauge!("httpgres_upstream_connections").set(self.held() as f64);
        BudgetPermit {
            permit: Some(permit),
            held: Arc::clone(&self.held),
        }
    }
}

/// RAII permit for one physical upstream connection.
#[derive(Debug)]
pub struct BudgetPermit {
    permit: Option<OwnedSemaphorePermit>,
    held: Arc<AtomicUsize>,
}

impl Drop for BudgetPermit {
    fn drop(&mut self) {
        if self.permit.take().is_some() {
            let left = self.held.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
            metrics::gauge!("httpgres_upstream_connections").set(left as f64);
        }
    }
}
