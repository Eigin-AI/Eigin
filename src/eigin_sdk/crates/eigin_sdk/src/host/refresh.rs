use super::{CredentialKind, ProviderSessionServices, SecretError};
use crate::{http::HttpOperation, oauth::*};
use std::collections::HashMap;

mod chat_gpt {
    pub(super) const CLIENT: &str = "dynamic_agent_client";
    pub(super) const TOKEN_ENDPOINT: &str = "https://auth.openai.com/api/accounts/oauth/token";
    pub(crate) const API: &str = "https://api.openai.com/v1";
}

mod infercom {
    pub(super) const CLIENT: &str = "tpc_sQ5yecK6rYJte4ssz4Eqoc";
    pub(super) const TOKEN_ENDPOINT: &str = "https://auth.infercom.ai/oauth/token";
    pub(super) const EXCHANGE_ENDPOINT: &str = "https://cloud.infercom.ai/oauth/token";
    pub(crate) const API: &str = "https://api.infercom.ai/v1";
}

pub(crate) use chat_gpt::API as CHAT_GPT_API;
pub(crate) use infercom::API as INFERCOM_API;

pub(super) fn config(kind: CredentialKind, client: Option<String>) -> OAuthRefreshConfig {
    match kind {
        CredentialKind::ChatGpt => OAuthRefreshConfig {
            token_endpoint: chat_gpt::TOKEN_ENDPOINT.into(),
            client_id: client.unwrap_or_else(|| chat_gpt::CLIENT.into()),
            extra_params: HashMap::from([("resource".into(), CHAT_GPT_API.into())]),
        },
        CredentialKind::Infercom => OAuthRefreshConfig {
            token_endpoint: infercom::TOKEN_ENDPOINT.into(),
            client_id: infercom::CLIENT.into(),
            extra_params: HashMap::new(),
        },
        CredentialKind::ApiKey => unreachable!("static keys never refresh"),
    }
}

impl ProviderSessionServices {
    pub(super) async fn exchange(
        &self,
        login_token: String,
    ) -> Result<RefreshedOAuthCredential, SecretError> {
        let fields = HashMap::from([
            (
                "grant_type".into(),
                "urn:ietf:params:oauth:grant-type:token-exchange".into(),
            ),
            (
                "subject_token_type".into(),
                "urn:ietf:params:oauth:token-type:access_token".into(),
            ),
            ("subject_token".into(), login_token),
            ("client_id".into(), infercom::CLIENT.into()),
        ]);
        let operation = HttpOperation::with_transport(self.transport.clone());
        let bytes = transport::post(infercom::EXCHANGE_ENDPOINT, fields, &operation)
            .await
            .map_err(|_| SecretError::RefreshUnavailable)?;
        let token: RefreshedOAuthCredential =
            serde_json::from_slice(&bytes).map_err(|_| SecretError::RefreshUnavailable)?;
        token.expires_in.ok_or(SecretError::RefreshUnavailable)?;
        Ok(token)
    }
}
