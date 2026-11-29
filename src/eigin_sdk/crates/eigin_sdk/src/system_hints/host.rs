use super::*;
use futures_channel::oneshot;
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

struct HostCompletion<T> {
    sender: Mutex<Option<oneshot::Sender<Result<T, SystemHintError>>>>,
}

impl<T> HostCompletion<T> {
    fn finish(&self, result: Result<T, SystemHintError>) -> bool {
        let sender = self.sender.lock().unwrap().take();
        sender.is_some_and(|sender| sender.send(result).is_ok())
    }
}

trait PendingHostRequest: Send + Sync {
    fn cancel(&self);
}

impl<T: Send> PendingHostRequest for HostCompletion<T> {
    fn cancel(&self) {
        self.finish(Err(SystemHintError::Cancelled));
    }
}

/// Single-use completion for a data read.
#[derive(uniffi::Object)]
pub struct SystemHintReadCompletion {
    state: Arc<HostCompletion<SystemHintDataResult>>,
}

#[uniffi::export]
impl SystemHintReadCompletion {
    /// Returns false after cancellation or an earlier completion.
    pub fn succeed(&self, response: SystemHintDataResult) -> bool {
        self.state.finish(Ok(response))
    }

    /// Reports read failure; optional-source policy is applied by the composer.
    pub fn fail(&self, message: String) -> bool {
        self.state.finish(Err(SystemHintError::Host { message }))
    }
}

/// Single-use completion for a durable effect.
#[derive(uniffi::Object)]
pub struct SystemHintEffectCompletion {
    state: Arc<HostCompletion<SystemHintEffectResult>>,
}

#[uniffi::export]
impl SystemHintEffectCompletion {
    /// Returns false after cancellation or an earlier completion.
    pub fn succeed(&self, response: SystemHintEffectResult) -> bool {
        self.state.finish(Ok(response))
    }

    /// Reports effect failure without rolling back completed host writes.
    pub fn fail(&self, message: String) -> bool {
        self.state.finish(Err(SystemHintError::Host { message }))
    }
}

/// Scoped data reads and durable effects, independent of section policy.
#[uniffi::export(callback_interface)]
pub trait SystemHintHost: Send + Sync {
    fn start_read(
        &self,
        operation_id: u64,
        scope: HintScope,
        request: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    );

    fn start_effect(
        &self,
        operation_id: u64,
        scope: HintScope,
        effect: SystemHintEffect,
        completion: Arc<SystemHintEffectCompletion>,
    );

    fn cancel_request(&self, operation_id: u64);
}

#[derive(Default)]
struct PendingHostRequests {
    closed: bool,
    pending: HashMap<u64, Arc<dyn PendingHostRequest>>,
}

static NEXT_CALL: AtomicU64 = AtomicU64::new(1);

pub(super) struct Host {
    adapter: Arc<dyn SystemHintHost>,
    calls: Mutex<PendingHostRequests>,
}

impl Host {
    pub fn new(adapter: Box<dyn SystemHintHost>) -> Arc<Self> {
        Arc::new(Self {
            adapter: adapter.into(),
            calls: Mutex::default(),
        })
    }

    pub fn check(&self) -> Result<(), SystemHintError> {
        if self.calls.lock().unwrap().closed {
            Err(SystemHintError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub fn close(&self) {
        let pending = {
            let mut calls = self.calls.lock().unwrap();
            calls.closed = true;
            std::mem::take(&mut calls.pending)
        };
        for (id, completion) in pending {
            completion.cancel();
            self.adapter.cancel_request(id);
        }
    }

    pub async fn read(
        &self,
        scope: &HintScope,
        request: SystemHintDataRequest,
    ) -> Result<SystemHintDataResult, SystemHintError> {
        self.call(|id, state| {
            self.adapter.start_read(
                id,
                scope.clone(),
                request,
                Arc::new(SystemHintReadCompletion { state }),
            );
        })
        .await
    }

    pub async fn perform(
        &self,
        scope: &HintScope,
        effect: SystemHintEffect,
    ) -> Result<SystemHintEffectResult, SystemHintError> {
        self.call(|id, state| {
            self.adapter.start_effect(
                id,
                scope.clone(),
                effect,
                Arc::new(SystemHintEffectCompletion { state }),
            );
        })
        .await
    }

    async fn call<T: Send + 'static>(
        &self,
        start: impl FnOnce(u64, Arc<HostCompletion<T>>),
    ) -> Result<T, SystemHintError> {
        let (sender, receiver) = oneshot::channel();
        let completion = Arc::new(HostCompletion {
            sender: Mutex::new(Some(sender)),
        });
        let id = NEXT_CALL.fetch_add(1, Ordering::Relaxed);
        {
            let mut calls = self.calls.lock().unwrap();
            if calls.closed {
                return Err(SystemHintError::Cancelled);
            }
            calls.pending.insert(id, completion.clone());
        }
        let _guard = HostRequestGuard {
            host: self,
            id,
            completion: completion.clone(),
        };
        start(id, completion);
        // Cancellation may re-enter while the host is registering its task.
        if self.check().is_err() {
            self.adapter.cancel_request(id);
        }
        let result = receiver.await.map_err(|_| SystemHintError::Cancelled)?;
        self.check()?;
        result
    }
}

struct HostRequestGuard<'a> {
    host: &'a Host,
    id: u64,
    completion: Arc<dyn PendingHostRequest>,
}

impl Drop for HostRequestGuard<'_> {
    fn drop(&mut self) {
        self.host.calls.lock().unwrap().pending.remove(&self.id);
        self.completion.cancel();
        self.host.adapter.cancel_request(self.id);
    }
}
