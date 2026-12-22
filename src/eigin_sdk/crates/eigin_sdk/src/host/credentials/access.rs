use super::{CredentialKind, ProviderLogin, ProviderSessionServices};
use crate::host::SecretError;
use std::sync::Arc;

#[uniffi::export]
impl ProviderSessionServices {
    /// Saves an OAuth login and supersedes any refresh for the previous login.
    pub fn save_login(&self, id: String, login: ProviderLogin) -> Result<(), SecretError> {
        ProviderLogin::verify(
            login.kind,
            login.client_id.as_deref(),
            login.id_token.as_deref(),
        )?;
        self.accounts.get(id)?.replace_login(Some(login), None)
    }

    /// Replaces a static provider key. An explicit empty key allows unauthenticated requests.
    pub fn save_api_key(&self, id: String, value: String) -> Result<(), SecretError> {
        self.accounts.get(id)?.replace_login(None, Some(value))
    }

    /// Clears a provider locally without exporting its credentials.
    pub fn disconnect(&self, id: String) -> Result<(), SecretError> {
        self.accounts.get(id)?.replace_login(None, None)
    }

    /// Clears an Infercom login and releases only its own grant for best-effort revocation.
    pub fn disconnect_infercom(&self, id: String) -> Result<Option<String>, SecretError> {
        self.accounts.get(id)?.disconnect_infercom()
    }

    /// Resolves access for connection checks outside generation.
    pub async fn token(
        self: Arc<Self>,
        id: String,
        kind: CredentialKind,
    ) -> Result<String, SecretError> {
        let lease = self.resolve_credential(id, kind).await?;
        lease.check()?;
        Ok(lease.token)
    }
}
