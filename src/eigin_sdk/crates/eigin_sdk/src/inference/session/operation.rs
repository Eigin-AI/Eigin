use super::*;
use futures_util::future::{AbortHandle, AbortRegistration, Abortable};
use std::sync::Mutex;

/// Single-use operation for opening a direct session. Cancel the session itself after open succeeds.
#[derive(uniffi::Object)]
pub struct ProviderSessionOperation {
    abort: AbortHandle,
    registration: Mutex<Option<AbortRegistration>>,
}

#[uniffi::export]
impl ProviderSessionOperation {
    /// Creates a cancellable operation without starting I/O.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let (abort, registration) = AbortHandle::new_pair();
        Arc::new(Self {
            abort,
            registration: Mutex::new(Some(registration)),
        })
    }

    /// Opens one session without routing.
    pub async fn open(
        &self,
        provider: Arc<PreparedProvider>,
        model: String,
        effort: Option<CatalogReasoningEffort>,
    ) -> Result<Arc<ProviderSession>, InferenceError> {
        let registration = self
            .registration
            .lock()
            .unwrap()
            .take()
            .ok_or(InferenceError::Busy)?;

        Abortable::new(provider.start_session(model, effort), registration)
            .await
            .unwrap_or(Err(InferenceError::Cancelled))
    }

    /// Cancels pending credential resolution, HTTP or retry backoff.
    pub fn cancel(&self) {
        self.abort.abort()
    }
}
