use super::*;

pub(super) type Event = Result<Option<InferenceEvent>, RequestError>;
pub(super) struct Script {
    pub(super) events: Vec<InferenceEvent>,
    pub(super) error: Option<RequestError>,
    pub(super) inline: Vec<InferenceToolCall>,
}
impl Script {
    pub(super) fn events(events: Vec<InferenceEvent>) -> Self {
        Self {
            events,
            error: None,
            inline: vec![],
        }
    }
}
#[derive(Default)]
pub(super) struct Host {
    pub(super) scripts: Mutex<VecDeque<Script>>,
    pub(super) reports: Arc<Mutex<Vec<crate::inference::routing::RoutingResult>>>,
    pub(super) contexts: Mutex<Vec<TurnContext>>,
    pub(super) events: Mutex<Vec<ChatTurnEvent>>,
    pub(super) executed: Mutex<Vec<InferenceToolCall>>,
    pub(super) waits: Mutex<HashMap<String, oneshot::Receiver<()>>>,
    pub(super) inline: Mutex<Vec<Arc<InlineTurnTools>>>,
    pub(super) refreshes: AtomicUsize,
    replacement: Mutex<Option<Arc<TurnToolRegistry>>>,
    prompts: Mutex<Vec<String>>,
    decisions: Mutex<VecDeque<Option<CallGrant>>>,
    prompt_wait: Mutex<Option<oneshot::Receiver<()>>>,
    terminal_wait: Mutex<Option<oneshot::Receiver<()>>>,
    start_wait: Mutex<Option<oneshot::Receiver<()>>>,
    saved: Mutex<Vec<Vec<String>>>,
    statuses: Mutex<Vec<(String, ToolStatus)>>,
    pub(super) local: AtomicBool,
    pub(super) search_result: AtomicBool,
    pub(super) terminate: AtomicBool,
    pub(super) next_wait: Mutex<Option<oneshot::Receiver<()>>>,
    pub(super) prepare_wait: Mutex<Option<oneshot::Receiver<()>>>,
    pub(super) drain_wait: Mutex<Option<oneshot::Receiver<()>>>,
    pub(super) reenter_on_cancel: AtomicBool,
}
impl ChatTurnHost for Host {
    fn prepare(
        &self,
        context: TurnContext,
        inline: Arc<InlineTurnTools>,
    ) -> BoxFuture<'_, Result<PreparedTurnRequest, RequestError>> {
        async move {
            self.contexts.lock().unwrap().push(context);
            self.inline.lock().unwrap().push(inline.clone());
            let wait = self.prepare_wait.lock().unwrap().take();
            if let Some(wait) = wait {
                let _ = wait.await;
            }
            let script = self
                .scripts
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected request");
            let mut events: VecDeque<Event> = script
                .events
                .into_iter()
                .map(|event| Ok(Some(event)))
                .collect();
            events.push_back(script.error.map_or(Ok(None), Err));
            Ok(PreparedTurnRequest {
                provider_id: "provider".into(),
                local: self.local.load(Ordering::SeqCst),
                routing: None,
                platform: Arc::new(Platform(Arc::new(Candidate {
                    events: Mutex::new(events),
                    reports: self.reports.clone(),
                    tools: Mutex::new(script.inline),
                    inline,
                    cancelled: AtomicBool::new(false),
                    wait: Mutex::new(self.next_wait.lock().unwrap().take()),
                    reenter_on_cancel: self.reenter_on_cancel.load(Ordering::SeqCst),
                }))),
            })
        }
        .boxed()
    }
    fn notify(&self, event: ChatTurnEvent) -> BoxFuture<'_, ()> {
        async move {
            self.events.lock().unwrap().push(event);
        }
        .boxed()
    }
    fn present(&self, work: TurnPresentation) -> BoxFuture<'_, ()> {
        async move {
            let drain = matches!(work, TurnPresentation::Drain);
            if drain {
                let wait = self.drain_wait.lock().unwrap().take();
                if let Some(wait) = wait {
                    let _ = wait.await;
                }
            }
        }
        .boxed()
    }
    fn invoke_host_tool(
        &self,
        handle: String,
        call: InferenceToolCall,
        completion: ToolCompletion,
    ) -> BoxFuture<'_, ToolExecution> {
        async move {
            assert_eq!(handle, format!("native:{}", call.name));
            self.executed.lock().unwrap().push(call.clone());
            let wait = self.waits.lock().unwrap().remove(&call.id);
            if let Some(wait) = wait {
                let _ = wait.await;
            }
            let mut result = LocalToolResult {
                tool_call_id: call.id,
                content: "result".into(),
                is_error: false,
            };
            if !self.search_result.load(Ordering::SeqCst) {
                return completion.complete(result, None);
            }
            result.content = SEARCH.into();
            use crate::screening::{ToolPartOrigin::*, ToolResultPolicy, ToolScreeningField};
            let fields = [("query", Unknown), ("content", External)]
                .into_iter()
                .map(|(key, origin)| ToolScreeningField {
                    format: None,
                    name: key.into(),
                    origin,
                    sources: if key == "content" {
                        vec![eigin_screening::relay_source("search")]
                    } else {
                        vec![]
                    },
                })
                .collect();
            completion.complete(
                result,
                Some(ToolResultPolicy {
                    fields,
                    error_origin: None,
                }),
            )
        }
        .boxed()
    }
    fn prompt(&self, call: InferenceToolCall) -> BoxFuture<'_, Option<CallGrant>> {
        async move {
            self.prompts.lock().unwrap().push(call.id);
            let decision = self
                .decisions
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected prompt");
            let wait = self.prompt_wait.lock().unwrap().take();
            if let Some(wait) = wait {
                let _ = wait.await;
            }
            decision
        }
        .boxed()
    }

    fn save_grant(&self, keys: Vec<String>) -> BoxFuture<'_, ()> {
        async move { self.saved.lock().unwrap().push(keys) }.boxed()
    }

    fn tool_status(&self, call: InferenceToolCall, status: ToolStatus) -> BoxFuture<'_, ()> {
        async move {
            self.statuses.lock().unwrap().push((call.id, status));
            let gate = if status == ToolStatus::Started {
                &self.start_wait
            } else {
                &self.terminal_wait
            };
            let wait = gate.lock().unwrap().take();
            if let Some(wait) = wait {
                let _ = wait.await;
            }
        }
        .boxed()
    }

    fn refresh_tools(&self) -> BoxFuture<'_, Option<Arc<TurnToolRegistry>>> {
        async move {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
            self.replacement
                .lock()
                .unwrap()
                .clone()
                .or_else(|| Some(super::super::test_registry(&["refreshed", "lookup"])))
        }
        .boxed()
    }
    fn signals(&self, _: TurnSignalBoundary) -> BoxFuture<'_, TurnSignals> {
        async {
            TurnSignals {
                terminate: self.terminate.load(Ordering::SeqCst),
                ..Default::default()
            }
        }
        .boxed()
    }
    fn classify_failure(&self, error: &RequestError) -> TurnFailure {
        match error {
            RequestError::Inference(InferenceError::Interrupted) => TurnFailure::Interruption,
            _ => TurnFailure::Terminal,
        }
    }
}
pub(super) struct Platform(Arc<Candidate>);
impl RequestPlatform for Platform {
    fn reported(
        &self,
        _: Option<crate::inference::request_driver::RequestReport>,
        result: crate::inference::routing::RoutingResult,
    ) {
        self.0.reports.lock().unwrap().push(result);
    }
    fn validate(&self, _: u64, _: String) -> BoxFuture<'_, Result<(), RequestError>> {
        async { Ok(()) }.boxed()
    }
    fn open(
        &self,
        _: u64,
        _: String,
        _: Option<CatalogReasoningEffort>,
    ) -> BoxFuture<'_, Result<Arc<dyn RequestCandidate>, RequestError>> {
        async { Ok(self.0.clone() as Arc<dyn RequestCandidate>) }.boxed()
    }
    fn cancel(&self, _: u64) {
        self.0.cancel();
    }
    fn refresh_catalog(&self, _: String) -> BoxFuture<'_, Option<RoutingInventory>> {
        async { None }.boxed()
    }
    fn refresh_health(&self, _: String) -> BoxFuture<'_, Vec<RoutingRemoteHealth>> {
        async { vec![] }.boxed()
    }
    fn wall_time(&self) -> f64 {
        0.0
    }
}
pub(super) struct Candidate {
    pub(super) reports: Arc<Mutex<Vec<crate::inference::routing::RoutingResult>>>,
    pub(super) events: Mutex<VecDeque<Event>>,
    pub(super) tools: Mutex<Vec<InferenceToolCall>>,
    pub(super) inline: Arc<InlineTurnTools>,
    pub(super) cancelled: AtomicBool,
    pub(super) wait: Mutex<Option<oneshot::Receiver<()>>>,
    pub(super) reenter_on_cancel: bool,
}
impl RequestCandidate for Candidate {
    fn next(&self) -> BoxFuture<'_, Event> {
        async {
            let wait = self.wait.lock().unwrap().take();
            if let Some(wait) = wait {
                let _ = wait.await;
            }
            let tools = std::mem::take(&mut *self.tools.lock().unwrap());
            for call in tools {
                self.inline.execute(call).await;
            }
            self.events.lock().unwrap().pop_front().unwrap_or(Ok(None))
        }
        .boxed()
    }
    fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) && self.reenter_on_cancel {
            let result = self.inline.execute(call("cancel-reentry")).now_or_never();
            assert!(result.is_some_and(|result| result.is_error));
        }
    }
}
pub(super) fn text(value: &str) -> InferenceEvent {
    InferenceEvent::ContentDelta { text: value.into() }
}
pub(super) fn finish() -> InferenceEvent {
    InferenceEvent::Finished {
        reason: InferenceFinishReason::Stop,
    }
}
pub(super) fn call(id: &str) -> InferenceToolCall {
    InferenceToolCall {
        id: id.into(),
        kind: "function".into(),
        name: "lookup".into(),
        arguments: "{}".into(),
    }
}
pub(super) fn batch(ids: &[&str]) -> Script {
    let mut events: Vec<_> = ids
        .iter()
        .map(|id| InferenceEvent::ToolCall { call: call(id) })
        .collect();
    events.push(InferenceEvent::Finished {
        reason: InferenceFinishReason::ToolCalls,
    });
    Script::events(events)
}
pub(super) fn operation(host: Arc<dyn ChatTurnHost>) -> Arc<ChatTurn> {
    configured_turn(host, None)
}

pub(super) fn recording_turn(
    host: Arc<dyn ChatTurnHost>,
) -> (Arc<ChatTurn>, crate::screening::AssessmentRecorder) {
    let recorder = crate::screening::AssessmentRecorder::default();
    (configured_turn(host, Some(recorder.clone())), recorder)
}

fn configured_turn(
    host: Arc<dyn ChatTurnHost>,
    recorder: Option<crate::screening::AssessmentRecorder>,
) -> Arc<ChatTurn> {
    registered_turn(
        host,
        recorder,
        super::super::test_registry(&["lookup", "get_weather"]),
    )
}

fn registered_turn(
    host: Arc<dyn ChatTurnHost>,
    recorder: Option<crate::screening::AssessmentRecorder>,
    registry: Arc<TurnToolRegistry>,
) -> Arc<ChatTurn> {
    ChatTurn::with_recorder(
        ChatTurnInput {
            messages: vec![],
            tools: Some(registry),
            model: "model".into(),
            initial_instruction: None,
            allow_interruption_recovery: true,
            propagate_stream_cancellation: false,
        },
        ModelRouter::new(),
        host,
        recorder,
    )
}

impl Host {
    pub(super) fn call_ids(&self) -> Vec<String> {
        self.executed
            .lock()
            .unwrap()
            .iter()
            .map(|call| call.id.clone())
            .collect()
    }
}

/// Runs one batch through the turn driver and records calls received by the host.
pub(crate) fn dispatch(events: Vec<InferenceEvent>) -> (bool, Vec<InferenceToolCall>) {
    let host = Arc::new(Host::default());
    host.terminate.store(true, Ordering::SeqCst);
    host.scripts
        .lock()
        .unwrap()
        .push_back(Script::events(events));
    let completed = block_on(operation(host.clone()).run()).is_ok();
    let calls = host.executed.lock().unwrap().clone();
    (completed, calls)
}

mod registry;

pub(super) const SEARCH: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../eigin_screening/tests/fixtures/tool-results/search.json"
));

pub(crate) fn test_registry(names: &[&str]) -> std::sync::Arc<TurnToolRegistry> {
    use crate::{agent::tool_registry::*, inference::InferenceToolDefinition};
    let tools = names
        .iter()
        .map(|name| ToolRegistration {
            binding: ToolBinding::Host {
                handle: format!("native:{name}"),
                definition: InferenceToolDefinition {
                    name: name.to_string(),
                    description: String::new(),
                    parameters_json: "{}".into(),
                },
            },
            interactive: false,
            capabilities: vec![],
        })
        .collect();
    TurnToolRegistry::new(
        tools,
        GrantContext {
            scope: crate::agent::tool_registry::ToolGrantScope::Preauthorized,
            ..Default::default()
        },
    )
    .unwrap()
}

impl ChatTurn {
    pub(in crate::agent::chat_turn) async fn execute_result(
        &self,
        call: InferenceToolCall,
    ) -> LocalToolResult {
        self.execute_tool(&call, super::super::tools::ToolExecutionMode::Batched)
            .await
            .into_result(&call)
    }
}
