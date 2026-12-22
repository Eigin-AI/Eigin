use super::{HostClock, SecretStore, credentials::Accounts, http::HttpTransport};
use std::sync::Arc;

/// Shared capability handle for requests and login changes in one storage domain.
#[derive(uniffi::Object)]
pub struct ProviderSessionServices {
    pub(crate) transport: Arc<dyn HttpTransport>,
    pub(super) clock: Box<dyn HostClock>,
    pub(super) accounts: Accounts,
}

#[uniffi::export]
impl ProviderSessionServices {
    /// Installs the stable adapters for this handle.
    #[uniffi::constructor]
    pub fn new(
        service: String,
        transport: Box<dyn HttpTransport>,
        secrets: Box<dyn SecretStore>,
        clock: Box<dyn HostClock>,
    ) -> Arc<Self> {
        Arc::new(Self {
            transport: transport.into(),
            clock,
            accounts: Accounts::new(service, secrets.into()),
        })
    }
}
