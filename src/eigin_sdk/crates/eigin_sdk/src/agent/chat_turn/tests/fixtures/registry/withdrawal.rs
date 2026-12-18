use super::*;

#[test]
fn invalidation_discards_a_pending_chat_grant_and_rechecks_after_start_notification() {
    block_on(async {
        for local in [false, true] {
            for pending_prompt in [true, false] {
                let registry = lookup();
                let decision = if pending_prompt { ForChat } else { Once };
                let host = scripted(local, vec![call("pending")], &[Some(decision)]);
                let (release, wait) = oneshot::channel();
                let gate = if pending_prompt {
                    &host.prompt_wait
                } else {
                    &host.start_wait
                };
                *gate.lock().unwrap() = Some(wait);
                let turn = registered_turn(host.clone(), None, registry.clone());
                let mut run = turn.run();
                assert!(futures::poll!(&mut run).is_pending());
                assert_eq!(*host.prompts.lock().unwrap(), ["pending"]);
                registry.invalidate();
                release.send(()).unwrap();
                run.await.unwrap();
                assert_eq!(results(&turn), [error("Tool is no longer available.")]);
                assert!(host.saved.lock().unwrap().is_empty());
                assert!(host.call_ids().is_empty());
            }
        }
    });
}

#[test]
fn stop_drops_the_prompt_before_a_replacement_reuses_the_call_id() {
    block_on(async {
        for local in [false, true] {
            let registry = lookup();
            let host = scripted(local, vec![call("same")], &[Some(ForChat)]);
            let (late, wait) = oneshot::channel();
            *host.prompt_wait.lock().unwrap() = Some(wait);
            let turn = registered_turn(host.clone(), None, registry.clone());
            let mut run = turn.run();
            assert!(futures::poll!(&mut run).is_pending());
            assert_eq!(*host.prompts.lock().unwrap(), ["same"]);
            let checkpoint = turn.stop();
            run.await.unwrap();
            let replacement = scripted(local, vec![call("same")], &[Some(Deny)]);
            let next = registered_turn(replacement.clone(), None, registry);
            assert!(late.send(()).is_err());
            next.run().await.unwrap();
            assert_eq!(results(&next), [error(DENIED)]);
            assert_eq!(turn.checkpoint(), checkpoint);
            host.assert_activity(&["same"], &[], &[]);
            replacement.assert_activity(&["same"], &[], &[]);
        }
    });
}

#[test]
fn revoked_native_result_never_enters_history() {
    block_on(async {
        for local in [false, true] {
            let registry = lookup();
            let host = scripted(local, vec![call("pending")], &[Some(Once)]);
            let (release, wait) = oneshot::channel();
            host.waits.lock().unwrap().insert("pending".into(), wait);
            let turn = registered_turn(host.clone(), None, registry.clone());
            let mut run = turn.run();
            assert!(futures::poll!(&mut run).is_pending());
            assert_eq!(host.call_ids(), ["pending"]);
            registry.invalidate();
            release.send(()).unwrap();
            run.await.unwrap();
            assert_eq!(results(&turn), [error("Tool is no longer available.")]);
        }
    });
}

#[test]
fn expired_mcp_session_reports_and_assesses_the_failure_once() {
    for local in [false, true] {
        let (host, registry) = expiring_call(local);
        let recorder = crate::screening::AssessmentRecorder::default();
        let turn = registered_turn(host, Some(recorder.clone()), registry.clone());
        block_on(turn.run()).unwrap();
        assert!(results(&turn)[0].contains("Session expired"));
        assert_eq!(recorder.lock().unwrap().len(), 1);
        assert!(registry.inventory().is_empty());
    }
}

fn expiring_call(local: bool) -> (Arc<Host>, Arc<TurnToolRegistry>) {
    let tool = crate::agent::tool_registry::expiring_tool();
    let name = tool.definition().name;
    let registry = TurnToolRegistry::new(
        vec![ToolRegistration {
            binding: ToolBinding::Mcp { tool },
            capabilities: vec![],
            interactive: false,
        }],
        GrantContext {
            scope: crate::agent::tool_registry::ToolGrantScope::Preauthorized,
            ..Default::default()
        },
    )
    .unwrap();
    let host = scripted(local, vec![named("expired", &name)], &[]);
    (host, registry)
}

#[test]
fn independent_revocation_during_failure_notification_excludes_expiration() {
    for local in [false, true] {
        let (host, registry) = expiring_call(local);
        block_on(async {
            let (release, wait) = oneshot::channel();
            *host.terminal_wait.lock().unwrap() = Some(wait);
            let turn = registered_turn(host, None, registry.clone());
            let mut run = turn.run();
            assert!(futures::poll!(&mut run).is_pending());
            registry.invalidate();
            release.send(()).unwrap();
            run.await.unwrap();
            assert_eq!(results(&turn), [error("Tool is no longer available.")]);
        });
    }
}
