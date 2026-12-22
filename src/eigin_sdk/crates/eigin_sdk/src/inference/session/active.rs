use super::*;
use futures_util::future::{Either, select};
use std::future::Future;

/// A single opened stream, cancelled when released.
#[derive(uniffi::Object)]
pub struct ProviderSession {
    stream: Arc<dyn ProviderStream>,
    credential: Option<CredentialLease>,
    responses: bool,
}

impl ProviderSession {
    pub(super) fn new(
        stream: Arc<dyn ProviderStream>,
        credential: Option<CredentialLease>,
        responses: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            stream,
            credential,
            responses,
        })
    }

    pub(super) async fn open(&self) -> Result<(), InferenceError> {
        self.active(self.stream.open()).await
    }

    pub(super) async fn wait_for_retry(&self, delay: Duration) -> Result<(), InferenceError> {
        self.cancel();
        self.active(async {
            clock::sleep_for(delay).await;
            Ok(())
        })
        .await
    }

    // Login changes stop open/read operations; ordinary token rotation keeps the login alive.
    async fn active<T>(
        &self,
        work: impl Future<Output = Result<T, InferenceError>>,
    ) -> Result<T, InferenceError> {
        let Some(credential) = &self.credential else {
            return work.await;
        };
        match select(credential.revoked.clone(), Box::pin(work)).await {
            Either::Left(_) => {
                self.cancel();
                Err(InferenceError::Cancelled)
            }
            Either::Right((result, _)) => result,
        }
    }

    pub(super) fn handle_credential_rejection(&self, error: InferenceError) -> InferenceError {
        if matches!(
            error,
            InferenceError::Http { status: 401, .. } | InferenceError::SubscriptionInvalidUser
        ) && let Some(credential) = &self.credential
            && let Err(failure) = credential.reject()
        {
            return failure.into();
        }
        error
    }
}

#[uniffi::export]
impl ProviderSession {
    /// Reads one ordered provider event.
    pub async fn next(&self) -> Result<Option<InferenceEvent>, InferenceError> {
        self.active(self.stream.next())
            .await
            .map_err(|error| self.handle_credential_rejection(error))
    }

    /// Releases the HTTP exchange and wakes any pending read.
    pub fn cancel(&self) {
        self.stream.cancel()
    }
}

impl Drop for ProviderSession {
    fn drop(&mut self) {
        self.cancel()
    }
}

impl RequestCandidate for ProviderSession {
    fn next(&self) -> BoxFuture<'_, Result<Option<InferenceEvent>, RequestError>> {
        async move {
            self.next()
                .await
                .map_err(|e| failure::classify(e, self.responses))
        }
        .boxed()
    }

    fn cancel(&self) {
        self.cancel()
    }
}
