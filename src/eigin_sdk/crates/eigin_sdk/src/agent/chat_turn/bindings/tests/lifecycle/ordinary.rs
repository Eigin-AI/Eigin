use super::*;
use crate::{
    inference::{InferenceEvent, InferenceFinishReason},
    screening::{ToolPartOrigin, ToolScreeningField},
};

#[test]
fn ordinary_run_stop_retains_late_completion_without_admitting_it() {
    after_stopped_dispatch(|callback, recorder| {
        let result = late_result();
        assert!(callback.succeed_with_policy(result.clone(), Some(content_policy())));
        assert!(!callback.succeed(result));
        assert!(!callback.reject());

        let assessments = recorder.lock().unwrap();
        let [(call_id, parts)] = assessments.as_slice() else {
            panic!("expected one assessment")
        };
        let [part] = parts.as_slice() else {
            panic!("expected one assessed part")
        };
        assert_eq!(
            (call_id.as_str(), part.text.as_str()),
            ("dispatched", "late é result")
        );
        assert_eq!(
            (part.origin, part.sources.as_slice()),
            (
                ToolPartOrigin::External,
                [String::from("https://example.com")].as_slice()
            )
        );
        assert!(part.revision.starts_with("dispatched:"));
    });
}

#[test]
fn ordinary_run_stop_rejects_late_synthetic_result_without_assessment() {
    after_stopped_dispatch(|callback, recorder| {
        let result = late_result();
        assert!(callback.reject_with_result(result.clone()));
        assert!(!callback.succeed(result));
        assert!(recorder.lock().unwrap().is_empty());
    });
}

fn after_stopped_dispatch(
    finish: impl FnOnce(&TurnToolCallback, &crate::screening::AssessmentRecorder),
) {
    block_on(async {
        let state = Arc::new(State::default());
        *state.request_events.lock().unwrap() = Some(
            [
                InferenceEvent::ToolCall {
                    call: InferenceToolCall {
                        id: "dispatched".into(),
                        kind: "function".into(),
                        name: "search".into(),
                        arguments: "{}".into(),
                    },
                },
                InferenceEvent::Finished {
                    reason: InferenceFinishReason::ToolCalls,
                },
            ]
            .into(),
        );
        let host = host::Host::new(Box::new(Host(state.clone())));
        let recorder = crate::screening::AssessmentRecorder::default();
        let operation = ChatTurnOperation::from_host(
            input(),
            crate::inference::routing::ModelRouter::new(),
            host,
            Some(recorder.clone()),
        );
        let mut run = Box::pin(operation.run());
        assert!(futures::poll!(&mut run).is_pending());
        assert!(state.preparing.lock().unwrap().take().unwrap().succeed(
            "provider".into(),
            true,
            None,
            Box::new(Host(state.clone())),
        ));
        assert!(futures::poll!(&mut run).is_pending());
        let callback = state
            .executing
            .lock()
            .unwrap()
            .take()
            .expect("ordinary dispatch");
        assert!(recorder.lock().unwrap().is_empty());

        let checkpoint = operation.stop();
        assert!(
            !checkpoint.is_empty(),
            "the assistant tool batch was checkpointed"
        );
        assert!(run.await.unwrap().is_empty());
        let retained = operation.retained_output();
        assert_eq!(operation.checkpoint(), checkpoint);
        assert!(recorder.lock().unwrap().is_empty());

        finish(&callback, &recorder);
        assert_eq!(operation.checkpoint(), checkpoint);
        assert_eq!(operation.retained_output(), retained);
    });
}

fn late_result() -> LocalToolResult {
    LocalToolResult {
        tool_call_id: "host-result-id".into(),
        content: "{\"result\":{\"content\":\"late é result\"},\"errors\":[]}".into(),
        is_error: false,
    }
}

fn content_policy() -> ToolResultPolicy {
    ToolResultPolicy {
        fields: vec![ToolScreeningField {
            format: None,
            name: "content".into(),
            origin: ToolPartOrigin::External,
            sources: vec!["https://example.com".into()],
        }],
        error_origin: None,
    }
}
