use super::*;

/// Schedules host work without blocking the Rust runtime or stop/checkpoint calls.
#[uniffi::export(callback_interface)]
pub trait TurnHost: Send + Sync {
    fn prepare(
        &self,
        operation_id: u64,
        context: TurnContext,
        inline: Arc<InlineTurnOperation>,
        completion: Arc<TurnPrepareCallback>,
    );
    fn notify(&self, operation_id: u64, event: ChatTurnEvent, completion: Arc<TurnNotifyCallback>);
    fn present(
        &self,
        operation_id: u64,
        work: TurnPresentation,
        completion: Arc<TurnNotifyCallback>,
    );
    fn prompt(
        &self,
        operation_id: u64,
        call: InferenceToolCall,
        completion: Arc<TurnGrantCallback>,
    );
    fn save_grant(&self, operation_id: u64, keys: Vec<String>, completion: Arc<TurnNotifyCallback>);
    fn tool_status(
        &self,
        operation_id: u64,
        call: InferenceToolCall,
        status: ToolStatus,
        completion: Arc<TurnNotifyCallback>,
    );
    fn invoke_host_tool(
        &self,
        operation_id: u64,
        handle: String,
        call: InferenceToolCall,
        completion: Arc<TurnToolCallback>,
    );
    fn refresh_tools(&self, operation_id: u64, completion: Arc<TurnToolsCallback>);
    fn signals(
        &self,
        operation_id: u64,
        boundary: TurnSignalBoundary,
        completion: Arc<TurnSignalsCallback>,
    );
    fn classify_failure(&self, error: RequestError) -> TurnFailure;
    fn cancel_operation(&self, operation_id: u64);
}

#[derive(Default)]
struct Calls {
    closed: bool,
    pending: HashMap<u64, PendingCall>,
}
struct PendingCall {
    completion: Arc<dyn Pending>,
    retain_result: bool,
}
static NEXT_OPERATION: AtomicU64 = AtomicU64::new(1);

pub(super) struct Host {
    host: Arc<dyn TurnHost>,
    calls: Mutex<Calls>,
}
impl Host {
    pub fn new(host: Box<dyn TurnHost>) -> Arc<Self> {
        Arc::new(Self {
            host: host.into(),
            calls: Mutex::default(),
        })
    }

    async fn call<T: Send + 'static>(
        &self,
        completion: Arc<Completion<T>>,
        retain_result: bool,
        dispatch: impl FnOnce(u64),
    ) -> Result<T, RequestError> {
        let id = NEXT_OPERATION.fetch_add(1, Ordering::Relaxed);
        {
            let mut calls = self.calls.lock().unwrap();
            if calls.closed {
                return Err(InferenceError::Cancelled.into());
            }
            calls.pending.insert(
                id,
                PendingCall {
                    completion: completion.clone(),
                    retain_result,
                },
            );
        }
        let _guard = Call {
            host: self,
            id,
            completion: completion.clone(),
            retain_result,
        };
        dispatch(id);
        if !self.calls.lock().unwrap().pending.contains_key(&id) {
            self.host.cancel_operation(id);
        }
        completion.wait().await
    }

    async fn acknowledge(&self, send: impl FnOnce(u64, Arc<TurnNotifyCallback>)) {
        let callback = Arc::new(TurnNotifyCallback::default());
        let _ = self
            .call(callback.0.clone(), false, |id| send(id, callback))
            .await;
    }

    pub fn close(&self) {
        let calls = {
            let mut calls = self.calls.lock().unwrap();
            calls.closed = true;
            std::mem::take(&mut calls.pending)
        };
        for (id, pending) in calls {
            if !pending.retain_result {
                pending.completion.cancel();
            }
            self.host.cancel_operation(id);
        }
    }
}
struct Call<'a> {
    host: &'a Host,
    id: u64,
    completion: Arc<dyn Pending>,
    retain_result: bool,
}
impl Drop for Call<'_> {
    fn drop(&mut self) {
        self.host.calls.lock().unwrap().pending.remove(&self.id);
        if !self.retain_result {
            self.completion.cancel();
        }
        self.host.host.cancel_operation(self.id);
    }
}

impl ChatTurnHost for Host {
    fn prepare(
        &self,
        context: TurnContext,
        inline: Arc<InlineTurnTools>,
    ) -> BoxFuture<'_, Result<PreparedTurnRequest, RequestError>> {
        async move {
            let callback = Arc::new(TurnPrepareCallback::default());
            self.call(callback.0.clone(), false, |id| {
                self.host
                    .prepare(id, context, Arc::new(InlineTurnOperation(inline)), callback)
            })
            .await
        }
        .boxed()
    }
    fn notify(&self, event: ChatTurnEvent) -> BoxFuture<'_, ()> {
        self.acknowledge(move |id, callback| self.host.notify(id, event, callback))
            .boxed()
    }
    fn present(&self, work: TurnPresentation) -> BoxFuture<'_, ()> {
        self.acknowledge(move |id, callback| self.host.present(id, work, callback))
            .boxed()
    }
    fn prompt(&self, call: InferenceToolCall) -> BoxFuture<'_, Option<CallGrant>> {
        async move {
            let callback = Arc::new(TurnGrantCallback::default());
            self.call(callback.0.clone(), false, |id| {
                self.host.prompt(id, call, callback)
            })
            .await
            .unwrap_or(None)
        }
        .boxed()
    }
    fn save_grant(&self, keys: Vec<String>) -> BoxFuture<'_, ()> {
        self.acknowledge(move |id, callback| self.host.save_grant(id, keys, callback))
            .boxed()
    }
    fn tool_status(&self, call: InferenceToolCall, status: ToolStatus) -> BoxFuture<'_, ()> {
        self.acknowledge(move |id, callback| self.host.tool_status(id, call, status, callback))
            .boxed()
    }
    fn invoke_host_tool(
        &self,
        handle: String,
        call: InferenceToolCall,
        completion: ToolCompletion,
    ) -> BoxFuture<'_, ToolExecution> {
        self.dispatch_tool(handle, call, completion).boxed()
    }
    fn refresh_tools(&self) -> BoxFuture<'_, Option<Arc<TurnToolRegistry>>> {
        async move {
            let callback = Arc::new(TurnToolsCallback::default());
            self.call(callback.0.clone(), false, |id| {
                self.host.refresh_tools(id, callback)
            })
            .await
            .unwrap_or(None)
        }
        .boxed()
    }
    fn signals(&self, boundary: TurnSignalBoundary) -> BoxFuture<'_, TurnSignals> {
        async move {
            let callback = Arc::new(TurnSignalsCallback::default());
            self.call(callback.0.clone(), false, |id| {
                self.host.signals(id, boundary, callback)
            })
            .await
            .unwrap_or(TurnSignals {
                cancelled: true,
                stopped: false,
                terminate: false,
            })
        }
        .boxed()
    }
    fn classify_failure(&self, error: &RequestError) -> TurnFailure {
        self.host.classify_failure(error.clone())
    }
}

impl Host {
    async fn dispatch_tool(
        &self,
        handle: String,
        call: InferenceToolCall,
        completion: ToolCompletion,
    ) -> ToolExecution {
        let callback = Arc::new(TurnToolCallback {
            completion: Mutex::new(Some(completion)),
            response: Arc::default(),
        });
        let cancelled = LocalToolResult {
            tool_call_id: call.id.clone(),
            content: "{}".into(),
            is_error: true,
        };
        self.call(callback.response.clone(), true, |id| {
            self.host.invoke_host_tool(id, handle, call, callback)
        })
        .await
        .unwrap_or_else(|_| ToolExecution::rejected(cancelled))
    }
}
