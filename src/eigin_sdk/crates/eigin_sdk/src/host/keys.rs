/// Existing secure storage namespaces shared by SDK and host operations.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum SecretNamespace {
    Provider,
    Mcp,
    Integration,
}

/// Account name for an identified service or one of its fields.
#[uniffi::export]
pub fn secret_account(
    service: String,
    namespace: SecretNamespace,
    id: String,
    suffix: Option<String>,
) -> String {
    let name = match namespace {
        SecretNamespace::Provider => "provider",
        SecretNamespace::Mcp => "mcp",
        SecretNamespace::Integration => "integration",
    };
    let id = uuid::Uuid::parse_str(&id)
        .map(|id| id.to_string().to_ascii_uppercase())
        .unwrap_or(id);
    let account = format!("{service}.{name}.{id}");
    match suffix {
        Some(field) => format!("{account}.{field}"),
        None => account,
    }
}

/// Account for the host's wallet collection.
#[uniffi::export]
pub fn wallet_account(service: String) -> String {
    format!("{service}.credits.wallets")
}

/// Account for the stable ChatGPT installation identifier.
#[uniffi::export]
pub fn chat_gpt_host_account(service: String) -> String {
    format!("{service}.provider.chatgpt.host_id")
}

/// Stable suffixes of existing OAuth accounts in protected storage.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum ProviderField {
    AccessToken,
    RefreshToken,
    TokenExpiry,
    ClientId,
    IdToken,
    Scope,
}

impl ProviderField {
    pub(super) fn suffix(self) -> &'static str {
        match self {
            Self::AccessToken => "access_token",
            Self::RefreshToken => "refresh_token",
            Self::TokenExpiry => "token_expiry",
            Self::ClientId => "client_id",
            Self::IdToken => "id_token",
            Self::Scope => "scope",
        }
    }
}

/// Returns the storage suffix for a provider field read by the host.
#[uniffi::export]
pub fn provider_field_suffix(field: ProviderField) -> String {
    field.suffix().into()
}
