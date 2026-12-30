//! The request loop the provider API clients share: a bearer token, one refresh after a 401, and backoff for the
//! responses a provider says can be retried. What differs between providers is an [`AuthorizedRequestPolicy`].

use calendar_core::failure::Failure;
use calendar_core::http::{HttpRequest, HttpResponse, HttpTransport};
use calendar_core::source_types::SourceError;
use calendar_core::time::Sleeper;

use crate::access_token_supplying::AccessTokenSupplying;

const MAX_RETRIES: u32 = 3;

/// What to do with a response that is neither a success nor a 401.
pub enum Rejection<E> {
    /// Give up with this error.
    Fail(E),
    /// Wait and send again; `exhausted` is the error once the retries are used up.
    Retry {
        /// The provider's `Retry-After` in seconds (see [`retry_after`]); `None` backs off exponentially.
        retry_after: Option<f64>,
        /// The error to give up with.
        exhausted: E,
    },
}

/// One provider's request and error rules.
pub trait AuthorizedRequestPolicy: Sync {
    /// The provider client's error type.
    type Error: From<Failure> + Send;

    /// The request to send with this access token. Called again for every attempt.
    fn request(&self, access_token: &str) -> Result<HttpRequest, Self::Error>;

    /// Reads a response that is neither a success (2xx) nor a 401.
    fn rejection(&self, response: &HttpResponse) -> Rejection<Self::Error>;
}

/// Sends the policy's request until it succeeds or fails, and returns the body of the successful response.
///
/// A first 401 drops the token and sends again; a second is `SourceError::AuthExpired`. A retried response is sent
/// again at most three times, after its `Retry-After` exactly, or else after 1, 2 and 4 seconds with jitter.
pub async fn send_authorized<P: AuthorizedRequestPolicy>(
    transport: &dyn HttpTransport,
    tokens: &dyn AccessTokenSupplying,
    sleep: &Sleeper,
    policy: &P,
) -> Result<Vec<u8>, P::Error> {
    let mut retries: u32 = 0;
    let mut refreshed_after_401 = false;
    loop {
        let token = tokens.access_token().await?;
        let response = transport.send(policy.request(&token)?).await?;
        match response.status {
            200..=299 => return Ok(response.body),
            401 => {
                if refreshed_after_401 {
                    return Err(Failure::Source(SourceError::AuthExpired).into());
                }
                refreshed_after_401 = true;
                tokens.invalidate().await;
            }
            _ => match policy.rejection(&response) {
                Rejection::Fail(error) => return Err(error),
                Rejection::Retry {
                    retry_after,
                    exhausted,
                } => {
                    retries += 1;
                    if retries > MAX_RETRIES {
                        return Err(exhausted);
                    }
                    // Honor Retry-After exactly; otherwise exponential backoff with jitter so several clients
                    // de-synchronize.
                    let fallback = f64::from(1u32 << (retries - 1)) * jitter();
                    sleep(retry_after.unwrap_or(fallback)).await?;
                }
            },
        }
    }
}

/// The `Retry-After` header as a number of seconds. (Swift's `Double(String)` also reads hexadecimal floats; a
/// Retry-After never uses them. A negative or non-finite value is ignored here: a sleeper
/// built on `Duration` would panic on it.)
pub fn retry_after(response: &HttpResponse) -> Option<f64> {
    response
        .header("retry-after")
        .and_then(|text| text.parse::<f64>().ok())
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
}

/// `Double.random(in: 0.5...1.0)` for the backoff. The jitter only spreads clients out, so a failing random source
/// falls back to the middle of the range instead of failing the request.
fn jitter() -> f64 {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        return 0.75;
    }
    let unit = (u64::from_le_bytes(bytes) >> 11) as f64 / (1u64 << 53) as f64;
    0.5 + unit * 0.5
}
