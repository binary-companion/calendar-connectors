//! A transport decorator that delays matching requests and counts how many are in flight.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use calendar_core::failure::Outcome;
use calendar_core::http::{HttpRequest, HttpResponse, HttpTransport};

use crate::fake_transport::FakeTransport;

/// Delays every request whose URL path contains a chosen fragment, records how many are in flight, and forwards the
/// request to the wrapped transport.
pub struct InFlightProbe {
    base: Arc<FakeTransport>,
    delay: Duration,
    path_fragment: String,
    active: AtomicUsize,
    peak: AtomicUsize,
    started: AtomicUsize,
}

impl InFlightProbe {
    /// Creates a probe that delays matching requests for `delay`, forwards them to `base`, and counts concurrency
    /// when the URL path contains `path_fragment`.
    pub fn new(
        base: Arc<FakeTransport>,
        delay: Duration,
        path_fragment: impl Into<String>,
    ) -> InFlightProbe {
        InFlightProbe {
            base,
            delay,
            path_fragment: path_fragment.into(),
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            started: AtomicUsize::new(0),
        }
    }

    /// How many matching requests have started.
    pub fn started(&self) -> usize {
        self.started.load(Ordering::SeqCst)
    }

    /// The highest number of matching requests in flight at once.
    pub fn peak(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }
}

/// Swift's `defer { active -= 1 }`: also runs when the request is dropped (cancelled).
struct InFlight<'a>(&'a AtomicUsize);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl HttpTransport for InFlightProbe {
    async fn send(&self, request: HttpRequest) -> Outcome<HttpResponse> {
        if !request.url.path().contains(&self.path_fragment) {
            return self.base.send(request).await;
        }
        let now_active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        let _in_flight = InFlight(&self.active);
        self.started.fetch_add(1, Ordering::SeqCst);
        self.peak.fetch_max(now_active, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        self.base.send(request).await
    }
}
