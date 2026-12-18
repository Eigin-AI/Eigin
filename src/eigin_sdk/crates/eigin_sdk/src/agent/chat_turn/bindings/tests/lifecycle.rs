use super::super::*;
use crate::inference::request_driver::{
    RequestEventCallback, RequestHealthCallback, RequestHost, RequestInventoryCallback,
    RequestUnitCallback,
};
use futures::executor::block_on;
use std::sync::Weak;

mod ordinary;

#[derive(Default)]
struct State {
    operation: Mutex<Weak<ChatTurnOperation>>,
    preparing: Mutex<Option<Arc<TurnPrepareCallback>>>,
    notifying: Mutex<Option<Arc<TurnNotifyCallback>>>,
    executing: Mutex<Option<Arc<TurnToolCallback>>>,
    cancellations: Mutex<Vec<u64>>,
    stop_during_notify: AtomicBool,
    request_events: Mutex<Option<std::collections::VecDeque<crate::inference::InferenceEvent>>>,
}
#[derive(Clone)]
struct Host(Arc<State>);
impl TurnHost for Host {
    fn present(&self, _: u64, _: TurnPresentation, completion: Arc<TurnNotifyCallback>) {
        completion.succeed();
    }
    fn prepare(
        &self,
        _: u64,
        _: TurnContext,
        _: Arc<InlineTurnOperation>,
        completion: Arc<TurnPrepareCallback>,
    ) {
        *self.0.preparing.lock().unwrap() = Some(completion);
    }
    fn notify(&self, _: u64, _: ChatTurnEvent, completion: Arc<TurnNotifyCallback>) {
        if self.0.stop_during_notify.load(Ordering::SeqCst) {
            self.0.operation.lock().unwrap().upgrade().unwrap().stop();
            *self.0.notifying.lock().unwrap() = Some(completion);
        } else {
            completion.succeed();
        }
    }
    fn prompt(&self, _: u64, _: InferenceToolCall, _: Arc<TurnGrantCallback>) {
        panic!("unexpected prompt")
    }
    fn save_grant(&self, _: u64, _: Vec<String>, _: Arc<TurnNotifyCallback>) {
        panic!("unexpected grant")
    }
    fn tool_status(
        &self,
        _: u64,
        _: InferenceToolCall,
        _: ToolStatus,
        callback: Arc<TurnNotifyCallback>,
    ) {
        callback.succeed();
    }
    fn invoke_host_tool(
        &self,
        _: u64,
        _: String,
        _: InferenceToolCall,
        completion: Arc<TurnToolCallback>,
    ) {
        assert!(
            self.0
                .executing
                .lock()
                .unwrap()
                .replace(completion)
                .is_none()
        );
    }
    fn refresh_tools(&self, _: u64, _: Arc<TurnToolsCallback>) {
        panic!("unexpected refresh");
    }
    fn signals(&self, _: u64, _: TurnSignalBoundary, _: Arc<TurnSignalsCallback>) {
        panic!("unexpected signals");
    }
    fn classify_failure(&self, _: RequestError) -> TurnFailure {
        TurnFailure::Terminal
    }
    fn cancel_operation(&self, id: u64) {
        self.0.cancellations.lock().unwrap().push(id);
    }
}
impl RequestHost for Host {
    fn reported(
        &self,
        _: Option<crate::inference::request_driver::RequestReport>,
        _: crate::inference::routing::RoutingResult,
    ) {
    }
    fn validate(&self, _: u64, _: u64, _: String, completion: Arc<RequestUnitCallback>) {
        assert!(
            self.0.request_events.lock().unwrap().is_some(),
            "late validation"
        );
        completion.succeed();
    }
    fn start_candidate(
        &self,
        _: u64,
        _: u64,
        _: String,
        _: Option<crate::model_catalog::CatalogReasoningEffort>,
        completion: Arc<RequestUnitCallback>,
    ) {
        assert!(
            self.0.request_events.lock().unwrap().is_some(),
            "late dispatch"
        );
        completion.succeed();
    }
    fn read(&self, _: u64, _: u64, completion: Arc<RequestEventCallback>) {
        completion.succeed(
            self.0
                .request_events
                .lock()
                .unwrap()
                .as_mut()
                .expect("late read")
                .pop_front(),
        );
    }
    fn refresh_catalog(&self, _: u64, _: String, _: Arc<RequestInventoryCallback>) {
        panic!("late catalog");
    }
    fn refresh_health(&self, _: u64, _: String, _: Arc<RequestHealthCallback>) {
        panic!("late health");
    }
    fn cancel_operation(&self, _: u64) {}
    fn cancel_candidate(&self, _: u64) {}
    fn wall_time(&self) -> f64 {
        0.0
    }
}
fn input() -> ChatTurnInput {
    ChatTurnInput {
        messages: vec![],
        tools: Some(crate::agent::chat_turn::test_registry(&["search"])),
        model: "model".into(),
        initial_instruction: None,
        allow_interruption_recovery: true,
        propagate_stream_cancellation: true,
    }
}

fn operation(state: Arc<State>) -> Arc<ChatTurnOperation> {
    let operation = ChatTurnOperation::new(
        input(),
        crate::inference::routing::ModelRouter::new(),
        Box::new(Host(state.clone())),
    );
    *state.operation.lock().unwrap() = Arc::downgrade(&operation);
    operation
}

#[test]
fn reentrant_stop_closes_again_after_host_registration() {
    block_on(async {
        let state = Arc::new(State::default());
        state.stop_during_notify.store(true, Ordering::SeqCst);
        let operation = operation(state.clone());
        assert!(operation.run().await.unwrap().is_empty());
        assert!(!state.notifying.lock().unwrap().as_ref().unwrap().succeed());
        let cancellations = state.cancellations.lock().unwrap();
        assert!(cancellations.len() >= 2);
        assert!(cancellations.iter().all(|id| *id == cancellations[0]));
        assert!(state.preparing.lock().unwrap().is_none());
    });
}

#[test]
fn dropped_run_and_stop_reject_late_prepared_capabilities() {
    block_on(async {
        for stop in [false, true] {
            let state = Arc::new(State::default());
            let operation = operation(state.clone());
            let mut run = Box::pin(operation.run());
            assert!(futures::poll!(&mut run).is_pending());
            assert!(matches!(
                operation.run().await,
                Err(ChatTurnError::AlreadyStarted)
            ));
            let callback = state.preparing.lock().unwrap().clone().unwrap();
            if stop {
                assert!(operation.stop().is_empty());
                assert!(run.await.unwrap().is_empty());
            } else {
                drop(run);
            }
            assert!(!callback.succeed(
                "provider".into(),
                true,
                None,
                Box::new(Host(state.clone()))
            ));
            assert!(operation.checkpoint().is_empty());
        }
    });
}

#[test]
fn completed_callback_assesses_original_error_even_after_close() {
    use crate::screening::ToolPartOrigin;

    for close in [false, true] {
        block_on(async {
            let state = Arc::new(State::default());
            let host = host::Host::new(Box::new(Host(state.clone())));
            let recorder = crate::screening::AssessmentRecorder::default();
            let turn = ChatTurn::with_recorder(
                input(),
                crate::inference::routing::ModelRouter::new(),
                host.clone(),
                Some(recorder.clone()),
            );
            let mut execution = Box::pin(turn.execute_result(InferenceToolCall {
                id: "dispatched".into(),
                kind: "function".into(),
                name: "search".into(),
                arguments: "{}".into(),
            }));
            assert!(futures::poll!(&mut execution).is_pending());
            let callback = state.executing.lock().unwrap().take().unwrap();
            if close {
                turn.stop();
                host.close();
            }
            let content = "{\"result\":{},\"errors\":[\"Permission denied\"]}";
            assert!(callback.succeed_with_policy(
                LocalToolResult {
                    tool_call_id: "host-result-id".into(),
                    content: content.into(),
                    is_error: true,
                },
                Some(ToolResultPolicy {
                    fields: vec![],
                    error_origin: Some(ToolPartOrigin::System),
                }),
            ));
            assert!(!callback.reject());
            let result = execution.await;
            assert_eq!(result.tool_call_id, "host-result-id");
            assert_eq!(result.content, content);
            assert!(result.is_error);
            let assessments = recorder.lock().unwrap();
            let [(call_id, parts)] = assessments.as_slice() else {
                panic!("expected one completed assessment")
            };
            assert_eq!(call_id, "dispatched");
            assert_eq!(parts.len(), 1);
            assert_eq!(parts[0].text, "Permission denied");
            assert_eq!(parts[0].origin, ToolPartOrigin::System);
            assert!(!parts[0].revision.is_empty());
            assert!(turn.checkpoint().is_empty());
        });
    }
}

#[test]
fn rejected_callback_returns_cancellation_without_assessment() {
    block_on(async {
        let state = Arc::new(State::default());
        let host = host::Host::new(Box::new(Host(state.clone())));
        let recorder = crate::screening::AssessmentRecorder::default();
        let turn = ChatTurn::with_recorder(
            input(),
            crate::inference::routing::ModelRouter::new(),
            host.clone(),
            Some(recorder.clone()),
        );
        let mut execution = Box::pin(turn.execute_result(InferenceToolCall {
            id: "rejected".into(),
            kind: "function".into(),
            name: "search".into(),
            arguments: "{}".into(),
        }));
        assert!(futures::poll!(&mut execution).is_pending());
        assert!(state.executing.lock().unwrap().take().unwrap().reject());
        let result = execution.await;
        assert_eq!(result.tool_call_id, "rejected");
        assert_eq!(result.content, "{}");
        assert!(result.is_error);
        assert!(recorder.lock().unwrap().is_empty());
    });
}

#[test]
fn custom_rejection_crosses_the_bridge_unchanged_without_assessment() {
    block_on(async {
        let state = Arc::new(State::default());
        let host = host::Host::new(Box::new(Host(state.clone())));
        let recorder = crate::screening::AssessmentRecorder::default();
        let turn = ChatTurn::with_recorder(
            input(),
            crate::inference::routing::ModelRouter::new(),
            host.clone(),
            Some(recorder.clone()),
        );
        let mut execution = Box::pin(turn.execute_result(InferenceToolCall {
            id: "cancelled-before-executor".into(),
            kind: "function".into(),
            name: "search".into(),
            arguments: "{}".into(),
        }));
        assert!(futures::poll!(&mut execution).is_pending());
        let callback = state.executing.lock().unwrap().take().unwrap();
        let rejected = LocalToolResult {
            tool_call_id: "cancelled-before-executor".into(),
            content: "{\"errors\":[\"Interrupted — café e\u{301}\"]}".into(),
            is_error: true,
        };
        assert!(callback.reject_with_result(rejected.clone()));
        assert!(!callback.succeed(rejected.clone()));
        let result = execution.await;
        assert_eq!(result.tool_call_id, rejected.tool_call_id);
        assert_eq!(result.content.as_bytes(), rejected.content.as_bytes());
        assert_eq!(result.is_error, rejected.is_error);
        assert!(recorder.lock().unwrap().is_empty());
        assert!(turn.checkpoint().is_empty());
    });
}

#[test]
fn closed_dispatch_returns_the_cancellation_result_without_assessment() {
    let host = host::Host::new(Box::new(Host(Arc::new(State::default()))));
    let recorder = crate::screening::AssessmentRecorder::default();
    let turn = ChatTurn::with_recorder(
        input(),
        crate::inference::routing::ModelRouter::new(),
        host.clone(),
        Some(recorder.clone()),
    );
    host.close();
    let result = block_on(turn.execute_result(InferenceToolCall {
        id: "not-dispatched".into(),
        kind: "function".into(),
        name: "search".into(),
        arguments: "{}".into(),
    }));
    assert!(result.is_error);
    assert_eq!(
        (result.tool_call_id.as_str(), result.content.as_str()),
        ("not-dispatched", "{}")
    );
    assert!(recorder.lock().unwrap().is_empty());
}
