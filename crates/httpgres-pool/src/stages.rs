//! Per-execution timing, scoped to the current future (including pipeline windows).
use std::{
    cell::Cell,
    future::Future,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, Debug)]
pub struct ExecutionStages {
    /// Time suspended during execution, including runtime scheduling delay.
    pub waiting: Duration,
    /// Wall time spent resolving prepared statements, including cache lookups.
    pub prepare: Duration,
    /// Synchronous encoder time, excluding waits on the row stream.
    pub encode: Duration,
}

tokio::task_local! { static STAGES: Cell<ExecutionStages>; }

pub async fn measure_execution<F: Future>(
    detailed: bool,
    future: F,
) -> (F::Output, ExecutionStages) {
    let mut waiting = Duration::ZERO;
    let mut suspended: Option<Instant> = None;
    let mut future = std::pin::pin!(future);
    let measured = std::future::poll_fn(|cx| {
        if let Some(start) = suspended.take() {
            waiting += start.elapsed();
        }
        let result = future.as_mut().poll(cx);
        if result.is_pending() {
            suspended = Some(Instant::now());
        }
        result
    });
    let (result, mut stages) = if detailed {
        STAGES
            .scope(Cell::default(), async {
                let result = measured.await;
                (result, STAGES.with(Cell::get))
            })
            .await
    } else {
        (measured.await, ExecutionStages::default())
    };
    stages.waiting = waiting;
    (result, stages)
}

pub(crate) fn encoding() -> impl Drop {
    struct Timer(Option<Instant>);
    impl Drop for Timer {
        fn drop(&mut self) {
            if let Some(start) = self.0 {
                STAGES.with(|cell| {
                    let mut stages = cell.get();
                    stages.encode += start.elapsed();
                    cell.set(stages);
                });
            }
        }
    }
    Timer(STAGES.try_with(|_| Instant::now()).ok())
}

pub(crate) async fn preparing<F: Future>(future: F) -> F::Output {
    let started = STAGES.try_with(|_| Instant::now()).ok();
    let result = future.await;
    if let Some(start) = started {
        STAGES.with(|cell| {
            let mut stages = cell.get();
            stages.prepare += start.elapsed();
            cell.set(stages);
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn suspended_time_and_optional_encoder_are_isolated() {
        for detailed in [true, false] {
            let (_, stages) = measure_execution(detailed, async {
                preparing(tokio::time::sleep(Duration::from_millis(3))).await;
                let _encoding = encoding();
                std::thread::sleep(Duration::from_millis(1));
            })
            .await;
            assert!(stages.waiting >= Duration::from_millis(2));
            assert_eq!(stages.encode.is_zero(), !detailed);
            assert_eq!(stages.prepare.is_zero(), !detailed);
        }
    }
}
