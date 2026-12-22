use crate::host::SecretError;

/// The stored authorization used by one configured provider.
#[derive(Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CredentialKind {
    ApiKey,
    ChatGpt,
    Infercom,
}

/// A new OAuth login. Expiry is absolute Unix time.
#[derive(uniffi::Record)]
pub struct ProviderLogin {
    pub kind: CredentialKind,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<f64>,
    pub client_id: Option<String>,
    pub id_token: Option<String>,
    pub scope: Option<String>,
}

impl ProviderLogin {
    // Existing ChatGPT accounts persist both identity fields; Infercom persists neither.
    pub(super) fn verify(
        kind: CredentialKind,
        client: Option<&str>,
        identity: Option<&str>,
    ) -> Result<(), SecretError> {
        match (kind, client, identity) {
            (CredentialKind::Infercom, None, None) => Ok(()),
            (CredentialKind::ChatGpt, Some(client), Some(identity))
                if !client.is_empty() && !identity.is_empty() =>
            {
                Ok(())
            }
            _ => Err(SecretError::WrongProvider),
        }
    }

    pub(super) fn usable_at(&self, now: f64) -> bool {
        !self.access_token.is_empty()
            && self
                .expires_at
                .is_some_and(|expiry| expiry.is_finite() && expiry.floor() > now + 60.)
    }
}
