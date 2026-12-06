use super::*;

#[test]
fn relay_claude_empty_fragments_only_fill_declared_zero_input_calls() {
    let zero = json!({"type":"object","properties":{}});
    let required =
        json!({"type":"object","properties":{"label":{"type":"string"}},"required":["label"]});
    for (relay, schema, tail, expected) in [
        (true, zero.clone(), Some(""), "{}"),
        (true, required.clone(), Some(""), ""),
        (
            true,
            required,
            Some(r#"{"label":"demo"}"#),
            r#"{"label":"demo"}"#,
        ),
        (true, zero.clone(), None, ""),
        (true, zero.clone(), Some("{"), "{"),
        (
            true,
            json!({"type":"object","properties":{},"minProperties":1}),
            Some(""),
            "",
        ),
        (false, zero, Some(""), ""),
    ] {
        let mut start = json!({"name":"check_status"});
        if tail.is_some() {
            start["arguments"] = json!("");
        }
        let body = sse(&[
            chunk(
                json!({"tool_calls":[{"index":0,"id":"call_1","function":start}]}),
                None,
            ),
            chunk(
                json!({"tool_calls":[{"index":0,"function":{"arguments":tail}}]}),
                Some("tool_calls"),
            ),
        ]);
        let (provider, _) = provider("https://example.test/v1", 200, body);
        let (events, result) = collect(
            &provider,
            InferenceCompletionInput {
                is_relay: relay,
                model_family: Some(InferenceModelFamily::Anthropic),
                tools: Some(vec![InferenceToolDefinition {
                    name: "check_status".into(),
                    description: String::new(),
                    parameters_json: schema.to_string(),
                }]),
                ..input()
            },
        );
        result.unwrap();
        let args: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                InferenceEvent::ToolCall { call } => Some(call.arguments.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(args, [expected]);
    }
}

#[test]
fn mixed_relay_claude_batch_is_validated_before_dispatch() {
    use crate::agent::chat_turn::tests::dispatch;

    for tail in [r#"{"label":"demo"}"#, ""] {
        let body = sse(&[
            chunk(
                json!({"tool_calls":[
                    {"index":0,"id":"a","function":{"name":"get_weather","arguments":""}},
                    {"index":1,"id":"b","function":{"name":"lookup","arguments":""}}
                ]}),
                None,
            ),
            chunk(
                json!({"tool_calls":[{"index":1,"function":{"arguments":tail}},{"index":0,"function":{"arguments":""}}]}),
                Some("tool_calls"),
            ),
        ]);
        let tools = [
            ("get_weather", json!({"type":"object","properties":{"latitude":{"type":"number"},"longitude":{"type":"number"},"forecast_days":{"type":"integer"}}})),
            ("lookup", json!({"type":"object","properties":{"label":{"type":"string"}},"required":["label"]})),
        ].map(|(name, schema)| InferenceToolDefinition { name:name.into(), description:String::new(), parameters_json:schema.to_string() });
        let (provider, _) = provider("https://example.test/v1", 200, body);
        let (events, result) = collect(
            &provider,
            InferenceCompletionInput {
                is_relay: true,
                model_family: Some(InferenceModelFamily::Anthropic),
                tools: Some(tools.into()),
                ..input()
            },
        );
        result.unwrap();
        let (completed, calls) = dispatch(events);
        assert_eq!(completed, !tail.is_empty());
        if tail.is_empty() {
            assert!(calls.is_empty());
        } else {
            assert_eq!(
                calls
                    .iter()
                    .map(|c| (c.id.as_str(), c.name.as_str(), c.arguments.as_str()))
                    .collect::<Vec<_>>(),
                [("a", "get_weather", "{}"), ("b", "lookup", tail)]
            );
        }
    }
}

#[test]
fn unreadable_or_incomplete_tool_delta_blocks_its_siblings() {
    for invalid in [
        json!({"index":0,"function":{"arguments":{}}}),
        json!({"index":1,"type":"function"}),
        json!({"index":1,"function":{"name":"clock","arguments":""}}),
        json!({"index":1,"id":"b","function":{"arguments":""}}),
    ] {
        let body = sse(&[
            chunk(
                json!({"tool_calls":[{"index":0,"id":"a","function":{"name":"clock","arguments":""}}]}),
                None,
            ),
            chunk(json!({"tool_calls":[invalid]}), None),
            chunk(json!({}), Some("tool_calls")),
        ]);
        let (provider, _) = provider("https://example.test/v1", 200, body);
        let (events, result) = collect(
            &provider,
            InferenceCompletionInput {
                is_relay: true,
                model_family: Some(InferenceModelFamily::Anthropic),
                tools: Some(vec![InferenceToolDefinition {
                    name: "clock".into(),
                    description: String::new(),
                    parameters_json: json!({"type":"object","properties":{}}).to_string(),
                }]),
                ..input()
            },
        );
        assert!(matches!(result, Err(InferenceError::InvalidData { .. })));
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, InferenceEvent::ToolCall { .. }))
        );
    }
}
