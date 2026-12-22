/// Failure accessing protected storage. Missing entries are successful reads of None.
#[derive(Debug, Clone, thiserror::Error, uniffi::Error)]
pub enum SecretError {
    #[error("Secure storage unavailable")]
    Unavailable,
    #[error("No usable credential")]
    Missing,
    #[error("Credential belongs to a different provider")]
    WrongProvider,
    #[error("Token refresh temporarily unavailable")]
    RefreshUnavailable,
}

/// A host's protected string store. Implementations must not reenter session services.
#[uniffi::export(callback_interface)]
pub trait SecretStore: Send + Sync {
    fn read(&self, key: String) -> Result<Option<String>, SecretError>;
    fn write(&self, key: String, value: String) -> Result<(), SecretError>;
    fn remove(&self, key: String) -> Result<(), SecretError>;
}
