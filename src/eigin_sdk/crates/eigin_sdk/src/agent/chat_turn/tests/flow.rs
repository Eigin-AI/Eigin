use super::*;

#[test]
fn cloud_tools_automatically_continue_with_results_and_updated_tools() {
    block_on(async {
        let host = Arc::new(Host::default());
        host.scripts.lock().unwrap().extend([
            batch(&["a", "b"]),
            Script::events(vec![text("answer"), finish()]),
        ]);
        let turn = operation(host.clone());
        let output = turn.run().boxed().await.unwrap();
        assert_eq!(host.call_ids(), ["a", "b"]);
        assert_eq!(
            output
                .iter()
                .map(|entry| entry.message.role.as_str())
                .collect::<Vec<_>>(),
            ["assistant", "tool", "tool", "assistant"]
        );
        assert_eq!(
            output.last().unwrap().message.content.as_deref(),
            Some("answer")
        );
        let contexts = host.contexts.lock().unwrap();
        assert_eq!(contexts.len(), 2);
        assert_eq!(contexts[1].output.len(), 3);
        assert_eq!(contexts[1].tools.as_ref().unwrap()[0].name, "refreshed");
        assert_eq!(turn.rounds_executed(), 2);
        assert_eq!(turn.retained_output().len(), 3);
    });
}

#[test]
fn local_inline_result_resumes_same_request_and_is_recorded_once() {
    block_on(async {
        let host = Arc::new(Host::default());
        host.local.store(true, Ordering::SeqCst);
        host.scripts.lock().unwrap().push_back(Script {
            inline: vec![call("inline")],
            ..Script::events(vec![text("answer"), finish()])
        });
        let turn = operation(host.clone());
        let output = turn.run().await.unwrap();
        assert_eq!(
            output
                .iter()
                .map(|entry| entry.message.role.as_str())
                .collect::<Vec<_>>(),
            ["assistant", "tool", "assistant"]
        );
        assert_eq!(host.call_ids(), ["inline"]);
        assert_eq!(host.contexts.lock().unwrap().len(), 1);
        assert_eq!(host.refreshes.load(Ordering::SeqCst), 0);
        let inline = host.inline.lock().unwrap()[0].clone();
        assert!(inline.execute(call("stale")).await.is_error);
        assert_eq!(turn.checkpoint(), output);
    });
}

#[test]
fn final_permitted_tool_batch_executes_and_refreshes_before_limit() {
    block_on(async {
        let host = Arc::new(Host::default());
        for _ in 0..40 {
            host.scripts.lock().unwrap().push_back(batch(&["call"]));
        }
        let turn = operation(host.clone());
        assert_eq!(turn.run().await.unwrap().len(), 80);
        assert_eq!(turn.rounds_executed(), 40);
        assert_eq!(host.refreshes.load(Ordering::SeqCst), 40);
        assert_eq!(host.executed.lock().unwrap().len(), 40);
    });
}

#[test]
fn interruption_and_missing_reply_share_recovery_allowance() {
    block_on(async {
        let host = Arc::new(Host::default());
        host.scripts.lock().unwrap().extend([
            Script {
                error: Some(InferenceError::Interrupted.into()),
                ..Script::events(vec![text("partial")])
            },
            Script::events(vec![text(" "), finish()]),
        ]);
        let turn = operation(host.clone());
        assert!(matches!(turn.run().await, Err(ChatTurnError::MissingReply)));
        let contexts = host.contexts.lock().unwrap();
        assert_eq!(contexts.len(), 2);
        assert_eq!(
            contexts[1].continuation,
            Some(crate::agent::TurnContinuation::Interrupted)
        );
        assert_eq!(
            contexts[1].output[0].message.content.as_deref(),
            Some("partial")
        );
    });
}

#[test]
fn local_interruption_does_not_start_recovery_request() {
    block_on(async {
        let host = Arc::new(Host::default());
        host.local.store(true, Ordering::SeqCst);
        host.scripts.lock().unwrap().push_back(Script {
            error: Some(InferenceError::Interrupted.into()),
            ..Script::events(vec![text("partial")])
        });
        let turn = operation(host.clone());
        assert!(matches!(
            turn.run().await,
            Err(ChatTurnError::Request(RequestError::Inference(
                InferenceError::Interrupted
            )))
        ));
        assert_eq!(host.contexts.lock().unwrap().len(), 1);
        assert_eq!(
            turn.checkpoint()[0].message.content.as_deref(),
            Some("partial")
        );
    });
}

#[test]
fn explicit_termination_after_tools_skips_refresh_and_another_request() {
    block_on(async {
        let host = Arc::new(Host::default());
        host.terminate.store(true, Ordering::SeqCst);
        host.scripts.lock().unwrap().push_back(batch(&["a", "b"]));
        let turn = operation(host.clone());
        assert_eq!(turn.run().await.unwrap().len(), 3);
        assert_eq!(host.call_ids(), ["a", "b"]);
        assert_eq!(host.refreshes.load(Ordering::SeqCst), 0);
        assert_eq!(host.contexts.lock().unwrap().len(), 1);
    });
}

#[test]
fn exhausted_recovery_checkpoints_prose_without_executing_partial_tool_calls() {
    block_on(async {
        let host = Arc::new(Host::default());
        host.scripts.lock().unwrap().extend([
            Script::events(vec![finish()]),
            Script::events(vec![
                text("partial"),
                InferenceEvent::ToolCall {
                    call: call("pending"),
                },
            ]),
        ]);
        let turn = operation(host.clone());
        assert!(turn.run().await.is_err());
        assert!(host.executed.lock().unwrap().is_empty());
        let checkpoint = turn.checkpoint();
        assert_eq!(checkpoint.len(), 1);
        assert_eq!(checkpoint[0].message.content.as_deref(), Some("partial"));
        assert!(checkpoint[0].message.tool_calls.is_none());
    });
}

#[test]
fn undeclared_completed_results_are_assessed_with_unique_revisions() {
    block_on(async {
        let host = Arc::new(Host::default());
        let (turn, recorder) = recording_turn(host.clone());
        for id in ["first", "second"] {
            let result = turn.execute_result(call(id)).await;
            assert_eq!(result.tool_call_id, id);
            assert_eq!(result.content, "result");
            assert!(!result.is_error);
        }
        assert_eq!(host.call_ids(), ["first", "second"]);
        let assessments = recorder.lock().unwrap();
        let observed: Vec<_> = assessments
            .iter()
            .map(|(call_id, parts)| {
                let [part] = parts.as_slice() else {
                    panic!("expected one whole-result assessment")
                };
                (call_id.as_str(), part.text.as_str(), part.origin)
            })
            .collect();
        use crate::screening::ToolPartOrigin::Unknown;
        assert_eq!(
            observed,
            [("first", "result", Unknown), ("second", "result", Unknown)]
        );
        assert_ne!(assessments[0].1[0].revision, assessments[1].1[0].revision);
    });
}

#[test]
fn ordinary_and_inline_assess_the_same_parts_and_preserve_transcript_bytes() {
    for inline in [false, true] {
        block_on(async {
            let host = Arc::new(Host::default());
            host.search_result.store(true, Ordering::SeqCst);
            host.local.store(inline, Ordering::SeqCst);
            host.terminate.store(true, Ordering::SeqCst);
            let script = if inline {
                Script {
                    inline: vec![call("1")],
                    ..Script::events(vec![text("answer"), finish()])
                }
            } else {
                batch(&["1"])
            };
            host.scripts.lock().unwrap().push_back(script);
            let (turn, recorder) = recording_turn(host.clone());
            let output = turn.run().await.unwrap();
            let message = output.iter().find(|e| e.message.role == "tool").unwrap();
            assert_eq!(message.message.content.as_deref(), Some(SEARCH));
            let submissions = recorder.lock().unwrap();
            let [(call_id, parts)] = submissions.as_slice() else {
                panic!("expected one submission")
            };
            assert_eq!(call_id, "1");
            let observed: Vec<_> = parts.iter().map(|p| serde_json::json!({"id":p.id,"text":p.text,"origin":format!("{:?}",p.origin),"sources":p.sources})).collect();
            let expected: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../eigin_screening/tests/fixtures/tool-results/search-parts.json"
            )))
            .unwrap();
            assert_eq!(observed, expected);
            assert!(parts.iter().all(|p| p.revision == parts[0].revision));
        })
    }
}
