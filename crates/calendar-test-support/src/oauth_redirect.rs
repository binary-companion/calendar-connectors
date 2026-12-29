//! A recording fake of the OAuth redirect session and interaction for connector tests.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use calendar_core::connection::{
    AuthorizationInteraction, CredentialField, OAuthRedirectSession,
};
use calendar_core::failure::Outcome;
use calendar_core::url_string::UrlString;

/// What the fake redirect answers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedirectMode {
    /// An authorization code with the expected state.
    Ok,
    /// `access_denied`, with the expected state (the user cancelled).
    Denied,
    /// An authorization code with a state that does not match.
    WrongState,
}

/// Records the authorization URLs shown and how often the session was closed.
#[derive(Default)]
pub struct RedirectRecorder {
    authorization_urls: Mutex<Vec<UrlString>>,
    close_count: Mutex<usize>,
}

impl RedirectRecorder {
    /// The authorization URLs passed to `authorize`, in order.
    pub fn urls(&self) -> Vec<UrlString> {
        self.authorization_urls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How many times a session was closed.
    pub fn closes(&self) -> usize {
        *self
            .close_count
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// A fake OAuth redirect session: reports `http://127.0.0.1:53211` as its redirect URI and returns a redirect on the
/// configured host.
pub struct FakeRedirectSession {
    recorder: Arc<RedirectRecorder>,
    mode: RedirectMode,
    redirect_host: String,
}

impl FakeRedirectSession {
    /// Creates a session that records into `recorder` and answers with `mode`, returning its redirect on
    /// `redirect_host` (for example `127.0.0.1` or `localhost`).
    pub fn new(
        recorder: Arc<RedirectRecorder>,
        mode: RedirectMode,
        redirect_host: impl Into<String>,
    ) -> FakeRedirectSession {
        FakeRedirectSession {
            recorder,
            mode,
            redirect_host: redirect_host.into(),
        }
    }
}

#[async_trait]
impl OAuthRedirectSession for FakeRedirectSession {
    fn redirect_uri(&self) -> UrlString {
        UrlString::parse("http://127.0.0.1:53211").unwrap()
    }

    async fn authorize(&self, authorization_url: &UrlString) -> Outcome<UrlString> {
        self.recorder
            .authorization_urls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(authorization_url.clone());
        let state = authorization_url.query_value("state").unwrap();
        let base = format!("http://{}:53211", self.redirect_host);
        let text = match self.mode {
            RedirectMode::Ok => format!("{base}/?code=the-code&state={state}"),
            RedirectMode::Denied => format!("{base}/?error=access_denied&state={state}"),
            RedirectMode::WrongState => format!("{base}/?code=x&state=nope"),
        };
        Ok(UrlString::parse(&text).unwrap())
    }

    async fn close(&self) {
        *self
            .recorder
            .close_count
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
    }
}

/// A fake [`AuthorizationInteraction`] that starts a [`FakeRedirectSession`] and records it.
pub struct FakeInteraction {
    /// The recorder shared by every session this interaction starts.
    pub recorder: Arc<RedirectRecorder>,
    mode: RedirectMode,
    redirect_host: String,
}

impl FakeInteraction {
    /// Creates an interaction whose returned redirect uses the loopback host `127.0.0.1`.
    pub fn new(mode: RedirectMode) -> FakeInteraction {
        FakeInteraction::with_redirect_host(mode, "127.0.0.1")
    }

    /// Creates an interaction whose returned redirect uses `redirect_host`.
    pub fn with_redirect_host(
        mode: RedirectMode,
        redirect_host: impl Into<String>,
    ) -> FakeInteraction {
        FakeInteraction {
            recorder: Arc::new(RedirectRecorder::default()),
            mode,
            redirect_host: redirect_host.into(),
        }
    }
}

#[async_trait]
impl AuthorizationInteraction for FakeInteraction {
    async fn begin_oauth_redirect(&self) -> Outcome<Box<dyn OAuthRedirectSession>> {
        Ok(Box::new(FakeRedirectSession::new(
            self.recorder.clone(),
            self.mode,
            self.redirect_host.clone(),
        )))
    }

    async fn prompt_credentials(
        &self,
        _fields: &[CredentialField],
    ) -> Outcome<BTreeMap<String, String>> {
        Ok(BTreeMap::new())
    }
}
