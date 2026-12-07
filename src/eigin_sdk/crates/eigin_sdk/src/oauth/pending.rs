use super::*;
use crate::http::HttpOperation;
use std::sync::Arc;

/// In-memory state for the browser round trip.
#[derive(uniffi::Object)]
pub struct PendingOAuth {
    config: OAuthConfig,
    url: String,
    state: String,
    verifier: String,
}

#[uniffi::export]
impl PendingOAuth {
    /// Prepare a fresh authorization before presenting the browser.
    #[uniffi::constructor]
    pub fn new(config: OAuthConfig) -> Result<Arc<Self>, OAuthError> {
        Self::prepare(config, oauth_verifier, oauth_state)
    }

    /// The URL for host presentation.
    pub fn authorization_url(&self) -> String {
        self.url.clone()
    }

    /// State to recognize the callback in a host-managed browser.
    pub fn state(&self) -> String {
        self.state.clone()
    }

    /// Validate the returned callback before exchanging the code.
    pub async fn finish(
        &self,
        callback: String,
        operation: Arc<HttpOperation>,
    ) -> Result<OAuthTokens, OAuthError> {
        let code = oauth_callback_code(callback, self.state.clone())?;
        oauth_exchange(self.config.clone(), code, self.verifier.clone(), operation).await
    }
}

impl PendingOAuth {
    pub(super) fn prepare(
        config: OAuthConfig,
        random_verifier: impl FnOnce() -> Result<String, OAuthError>,
        random_state: impl FnOnce() -> Result<String, OAuthError>,
    ) -> Result<Arc<Self>, OAuthError> {
        let verifier = random_verifier()?;
        let state = random_state()?;
        let url = oauth_authorization_url(
            config.clone(),
            oauth_challenge(verifier.clone()),
            state.clone(),
        )?;
        Ok(Arc::new(Self {
            config,
            url,
            state,
            verifier,
        }))
    }
}
