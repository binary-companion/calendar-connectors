//! Sleepers for tests: one records durations, one returns at once, and one yields to the runtime.

use std::sync::{Arc, Mutex, PoisonError};

use calendar_core::time::Sleeper;

/// Records every sleep duration, in order, and returns at once.
#[derive(Default)]
pub struct SleepRecorder {
    durations: Mutex<Vec<f64>>,
}

impl SleepRecorder {
    /// The seconds asked of every sleep, in order.
    pub fn durations(&self) -> Vec<f64> {
        self.durations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The [`Sleeper`] that records into this recorder.
    pub fn sleeper(self: &Arc<Self>) -> Sleeper {
        let recorder = self.clone();
        Arc::new(move |seconds| {
            recorder
                .durations
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(seconds);
            Box::pin(async { Ok(()) })
        })
    }
}

/// A sleeper that returns at once and records nothing.
pub fn instant_sleeper() -> Sleeper {
    Arc::new(|_| Box::pin(async { Ok(()) }))
}

/// A sleeper that only yields to the runtime, so a polling monitor on a single-threaded runtime lets other tasks run.
pub fn yielding_sleeper() -> Sleeper {
    Arc::new(|_| {
        Box::pin(async {
            tokio::task::yield_now().await;
            Ok(())
        })
    })
}
