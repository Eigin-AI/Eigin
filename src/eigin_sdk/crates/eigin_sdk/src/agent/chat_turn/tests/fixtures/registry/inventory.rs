use super::*;

#[test]
fn inventory_and_dispatch_agree_on_defaults_chat_grants_blocks_and_discovery() {
    let grants = GrantContext {
        built_in: [("blocked".into(), Never), ("mcp_server".into(), Always)].into(),
        discovered: [("remote_block".into(), Never), ("remote_ask".into(), Ask)].into(),
        chat: vec!["read".into(), "blocked".into(), "remote_block".into()],
        ..prompting()
    };
    let remote = |key| GrantCapability {
        discovered: true,
        ..capability(key)
    };
    let cases = [
        (
            "default",
            vec![GrantCapability {
                default_permission: Always,
                ..capability("default")
            }],
        ),
        ("chat", vec![capability("read")]),
        ("mixed", vec![capability("read"), capability("write")]),
        ("blocked", vec![capability("write"), capability("blocked")]),
        (
            "fixed",
            vec![GrantCapability {
                user_configurable: false,
                ..capability("blocked")
            }],
        ),
        ("fallback", vec![remote("fallback")]),
        ("remote_block", vec![remote("remote_block")]),
        ("remote_ask", vec![remote("remote_ask")]),
    ];
    let tools = cases
        .iter()
        .map(|(name, caps)| ToolRegistration {
            capabilities: caps.clone(),
            ..native(name)
        })
        .collect();
    let registry = TurnToolRegistry::new(tools, grants).unwrap();
    let expected = [
        "default",
        "chat",
        "mixed",
        "fixed",
        "fallback",
        "remote_ask",
    ];
    for local in [false, true] {
        let calls = cases.iter().map(|(name, _)| named(name, name)).collect();
        let host = scripted(local, calls, &[Some(Once), Some(Once)]);
        let turn = registered_turn(host.clone(), None, registry.clone());
        block_on(turn.run()).unwrap();
        let contexts = host.contexts.lock().unwrap();
        let offered = contexts[0].tools.as_ref().unwrap();
        assert_eq!(
            offered.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            expected
        );
        host.assert_activity(&["mixed", "remote_ask"], &expected, &[]);
        for index in [3, 6] {
            let name = cases[index].0;
            assert_eq!(
                results(&turn)[index],
                error(&format!(
                    "Your current permissions block `{name}`. Do not retry it. Continue without it. If you need it to answer, explain what you cannot do and ask the user to provide the missing information."
                ))
            );
        }
    }
}

#[test]
fn only_trusted_scopes_allow_a_tool_without_capabilities_or_approval() {
    use crate::agent::tool_registry::ToolGrantScope::*;
    for local in [false, true] {
        for (scope, calls) in [
            (Chat, 0),
            (Onboarding, 1),
            (SpaceSetup, 1),
            (Preauthorized, 1),
        ] {
            let tool = ToolRegistration {
                capabilities: vec![],
                ..native("lookup")
            };
            let registry = TurnToolRegistry::new(
                vec![tool],
                GrantContext {
                    scope,
                    ..Default::default()
                },
            )
            .unwrap();
            let host = scripted(local, vec![call("empty")], &[]);
            block_on(registered_turn(host.clone(), None, registry).run()).unwrap();
            assert_eq!(host.call_ids().len(), calls);
        }
    }
}

#[test]
fn duplicate_name_with_different_native_handles_rejects_the_snapshot() {
    let mut second = native("lookup");
    let ToolBinding::Host { handle, .. } = &mut second.binding else {
        unreachable!()
    };
    *handle = "another".into();
    assert!(
        matches!(TurnToolRegistry::new(vec![native("lookup"), second], prompting()), Err(RegistryError::InvalidName { name }) if name == "lookup")
    );
}

#[test]
fn refresh_changes_inventory_and_dispatch_but_preserves_denial_through_recovery() {
    let host = scripted(false, vec![call("first")], &[Some(Deny), Some(Once)]);
    let initial =
        TurnToolRegistry::new(vec![native("lookup"), native("old")], prompting()).unwrap();
    *host.replacement.lock().unwrap() =
        Some(TurnToolRegistry::new(vec![native("new"), native("lookup")], prompting()).unwrap());
    host.scripts.lock().unwrap().insert(
        1,
        Script {
            error: Some(InferenceError::Interrupted.into()),
            ..Script::events(vec![text("partial")])
        },
    );
    host.scripts.lock().unwrap().insert(
        2,
        cloud(vec![
            named("again", "lookup"),
            named("withdrawn", "old"),
            named("added", "new"),
        ]),
    );
    let turn = registered_turn(host.clone(), None, initial);
    block_on(turn.run()).unwrap();
    assert_eq!(
        results(&turn),
        [
            error(DENIED),
            error(DENIED),
            error("Tool is no longer available."),
            "result".into()
        ]
    );
    host.assert_activity(&["first", "added"], &["added"], &[]);
    let contexts = host.contexts.lock().unwrap();
    for context in &contexts[1..] {
        assert_eq!(
            context
                .tools
                .as_ref()
                .unwrap()
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>(),
            ["new", "lookup"]
        );
    }
}
