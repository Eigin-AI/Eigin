use super::*;

#[test]
fn denial_is_per_name_across_arguments_and_shared_grants_and_ends_with_submission() {
    for local in [false, true] {
        let registry =
            TurnToolRegistry::new(vec![native("lookup"), native("other")], prompting()).unwrap();
        let host = scripted(
            local,
            vec![
                named("first", "lookup"),
                named("changed", "lookup"),
                named("sibling", "other"),
                named("again", "lookup"),
            ],
            &[Some(Deny), Some(ForChat)],
        );
        let recorder = crate::screening::AssessmentRecorder::default();
        let turn = registered_turn(host.clone(), Some(recorder.clone()), registry.clone());
        block_on(turn.run()).unwrap();
        assert_eq!(
            results(&turn),
            [error(DENIED), error(DENIED), "result".into(), error(DENIED)]
        );
        host.assert_activity(&["first", "sibling"], &["sibling"], &[vec!["read"]]);
        assert_eq!(recorder.lock().unwrap().len(), 1);
        use ToolStatus::*;
        let statuses: Vec<_> = turn
            .checkpoint()
            .into_iter()
            .filter_map(|entry| entry.tool_status)
            .collect();
        assert_eq!(statuses, [Denied, Denied, Succeeded, Denied]);
        assert_eq!(
            *host.statuses.lock().unwrap(),
            [
                ("first".into(), Denied),
                ("changed".into(), Denied),
                ("sibling".into(), Started),
                ("sibling".into(), Succeeded),
                ("again".into(), Denied)
            ]
        );

        let next = scripted(local, vec![call("first")], &[Some(Once)]);
        block_on(registered_turn(next.clone(), None, registry).run()).unwrap();
        next.assert_activity(&["first"], &["first"], &[]);
    }
}

#[test]
fn missing_response_and_once_do_not_grant_or_deny_future_calls() {
    for local in [false, true] {
        let host = scripted(
            local,
            ["cancel", "once", "chat", "covered"].map(call).into(),
            &[None, Some(Once), Some(ForChat)],
        );
        let turn = registered_turn(host.clone(), None, lookup());
        block_on(turn.run()).unwrap();
        host.assert_activity(
            &["cancel", "once", "chat"],
            &["once", "chat", "covered"],
            &[vec!["read"]],
        );
        assert_eq!(host.statuses.lock().unwrap()[0].1, ToolStatus::Failed);
    }
}

#[test]
fn no_ui_and_unregistered_names_fail_without_prompt_execution_or_assessment() {
    for local in [false, true] {
        let host = scripted(
            local,
            vec![
                call("ask"),
                named("sdk", "web_search"),
                named("remote", "mcp_server_lookup"),
            ],
            &[],
        );
        let recorder = crate::screening::AssessmentRecorder::default();
        let registry =
            TurnToolRegistry::new(vec![native("lookup")], GrantContext::default()).unwrap();
        let turn = registered_turn(host.clone(), Some(recorder.clone()), registry);
        block_on(turn.run()).unwrap();
        let stale = error("Tool is no longer available.");
        assert_eq!(
            results(&turn),
            [
                error(
                    "Using `lookup` requires approval, but the user cannot respond to a permission request here. Continue without it if you can. Otherwise, explain why you need it and ask the user to return to the conversation and tell you when they can respond. Only then request approval again."
                ),
                stale.clone(),
                stale
            ]
        );
        host.assert_activity(&[], &[], &[]);
        assert!(recorder.lock().unwrap().is_empty());
        assert!(
            host.statuses
                .lock()
                .unwrap()
                .iter()
                .all(|(_, status)| *status == ToolStatus::Failed)
        );
    }
}

#[test]
fn concurrent_inline_waiter_rechecks_the_first_decision_without_a_second_prompt() {
    block_on(async {
        for decision in [Deny, ForChat] {
            let host = scripted(true, vec![], &[Some(decision)]);
            let (resume, wait) = oneshot::channel();
            *host.next_wait.lock().unwrap() = Some(wait);
            let (answer, wait) = oneshot::channel();
            *host.prompt_wait.lock().unwrap() = Some(wait);
            let turn = registered_turn(host.clone(), None, lookup());
            let mut run = turn.run();
            assert!(futures::poll!(&mut run).is_pending());
            let inline = host.inline.lock().unwrap()[0].clone();
            let mut first = inline.execute(call("first")).boxed();
            let mut second = inline.execute(named("second", "lookup")).boxed();
            assert!(futures::poll!(&mut first).is_pending());
            assert!(futures::poll!(&mut second).is_pending());
            assert!(host.call_ids().is_empty());
            answer.send(()).unwrap();
            let expected = if decision == Deny {
                error(DENIED)
            } else {
                "result".into()
            };
            assert_eq!(first.await.content, expected);
            assert_eq!(second.await.content, expected);
            resume.send(()).unwrap();
            run.await.unwrap();
            assert_eq!(*host.prompts.lock().unwrap(), ["first"]);
            assert_eq!(
                host.saved.lock().unwrap().len(),
                usize::from(decision == ForChat)
            );
            assert_eq!(host.call_ids().len(), if decision == Deny { 0 } else { 2 });
        }
    });
}
