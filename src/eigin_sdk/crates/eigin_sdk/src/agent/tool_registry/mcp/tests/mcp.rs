use super::server::{body, call, setup};
use crate::agent::tool_registry::{McpTool, PendingHttpRequests};
use futures::{FutureExt, executor::block_on};
use serde_json::{Value, json};
use std::sync::Arc;

#[test]
fn reconnect_reuses_the_original_remote_name_and_typed_arguments_once() {
    let success = json!({"content":[{"type":"text","text":"ok"},{"type":"image","data":"YQ==","mimeType":"image/png"}]});
    let (server, session, tool) = setup(true, false, vec![json!("lost reply"), success]);
    let definition = tool.definition();
    assert_eq!(definition.name, call().name);
    assert_eq!(definition.description, "MCP tool: run.it");
    assert_eq!(
        serde_json::from_str::<Value>(&definition.parameters_json).unwrap(),
        json!({
            "type":"object", "properties":{"x":{"type":"array", "enum":["a"],"description":"No description provided.","items":{"type":"string"}}},"required":["x"]
        })
    );
    let args = json!({"x":[true,1,0.5,null,{"b":false}]});
    let reply = block_on(tool.execute(&call(), &args, &PendingHttpRequests::default(), || true));
    let result = reply.result;
    assert_eq!(
        (
            reply.session_expired,
            result.is_error,
            result.tool_call_id.as_str()
        ),
        (false, false, "abc")
    );
    assert_eq!(
        result.content,
        r#"{"result":{"output":"ok\n[Image: image\/png, 4 chars base64]"}}"#
    );
    let instructions = session.instructions();
    assert_eq!(instructions.as_deref(), Some("v2"));
    assert!(tool.is_current());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 8);
    for batch in requests.as_chunks::<4>().0 {
        let methods: Vec<_> = batch.iter().map(|r| body(r)["method"].clone()).collect();
        assert_eq!(
            methods,
            [
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/call"
            ]
        );
        assert_eq!(
            body(&batch[3])["params"],
            json!({"name":"run.it", "arguments":args})
        );
    }
}

#[test]
fn changed_unprojected_schema_or_revoked_approval_prevents_replay() {
    for changed in [true, false] {
        let (server, session, tool) = setup(true, changed, vec![json!("lost reply")]);
        let result = block_on(tool.execute(
            &call(),
            &json!({}),
            &PendingHttpRequests::default(),
            || changed || session.instructions().as_deref() == Some("v1"),
        ))
        .result;
        assert!(result.is_error);
        assert_eq!(tool.is_current(), !changed);
        server.assert_request_count(7);
    }
}

#[test]
fn returned_errors_timeouts_and_cancellation_never_reconnect() {
    for reply in [
        json!({"isError":true,"content":[{"type":"text","text":"remote error"}]}),
        json!("timed out"),
        json!("cancelled"),
    ] {
        let (server, _, tool) = setup(true, false, vec![reply.clone()]);
        let result = block_on(tool.execute(
            &call(),
            &json!({}),
            &PendingHttpRequests::default(),
            || true,
        ))
        .result;
        assert!(result.is_error);
        if reply.is_object() {
            assert_eq!(result.content, r#"{"errors":["remote error"]}"#);
        }
        server.assert_request_count(4);
        assert!(tool.is_current());
    }
}

#[test]
fn missing_retry_token_withdraws_the_session() {
    let (server, session, tool) = setup(false, false, vec![json!("lost reply")]);
    let result = block_on(tool.execute(
        &call(),
        &json!({}),
        &PendingHttpRequests::default(),
        || true,
    ))
    .result;
    assert!(result.content.contains("Session expired"));
    assert!(session.instructions().is_none());
    assert!(!tool.is_current());
    server.assert_request_count(4);
}

#[test]
fn disconnect_aborts_pending_http_and_rediscovery_cannot_revive_old_handles() {
    let (server, session, tool) = setup(true, false, vec![Value::Null]);
    let call = call();
    let args = json!({});
    let scope = PendingHttpRequests::default();
    let mut pending = Box::pin(tool.execute(&call, &args, &scope, || true));
    assert!(pending.as_mut().now_or_never().is_none());
    session.disconnect();
    assert_eq!(server.closed.lock().unwrap().len(), 4);
    assert!(block_on(pending).result.is_error);
    let replacement = block_on(session.discover()).unwrap();
    assert!(replacement[0].is_current());
    assert!(!tool.is_current());
    assert!(
        block_on(tool.execute(&call, &args, &PendingHttpRequests::default(), || true))
            .result
            .is_error
    );
    server.assert_request_count(7);
}

#[test]
fn truncates_success_at_swift_character_boundaries() {
    let prefix = "👩‍💻".repeat(20_000);
    let success = json!({"content":[{"type":"text","text":format!("{prefix}x")}]});
    let (_, _, tool) = setup(true, false, vec![success]);
    let result = block_on(tool.execute(
        &call(),
        &json!({}),
        &PendingHttpRequests::default(),
        || true,
    ))
    .result;
    assert_eq!(
        serde_json::from_str::<Value>(&result.content).unwrap(),
        json!({
            "result":{"output":prefix}, "warnings":["Output truncated from 20001 to 20000 characters."]
        })
    );
}

#[test]
fn renders_embedded_resource_metadata_with_the_swift_content_description() {
    let reply = json!({"content":[{"type":"resource","resource":{
        "uri":"file:///page","text":"it's here","_meta":{"origin":["local",true,42]}
    }}]});
    let (_, _, tool) = setup(true, false, vec![reply]);
    let result = block_on(tool.execute(
        &call(),
        &json!({}),
        &PendingHttpRequests::default(),
        || true,
    ))
    .result;
    let envelope: Value = serde_json::from_str(&result.content).unwrap();
    assert_eq!(
        envelope["result"]["output"],
        r#"[Resource: Content(uri: "file:///page", mimeType: nil, text: Optional("it\'s here"), blob: nil, _meta: Optional(MCP.Metadata(fields: ["origin": [local, true, 42]])))]"#
    );
}

#[test]
fn multiline_sse_and_oversized_replies_do_not_repeat_effects() {
    for large in [false, true] {
        let reply =
            json!({"stream":!large, "oversize":large, "content":[{"type":"text","text":"done"}]});
        let (server, _, tool) = setup(true, false, vec![reply]);
        let result = block_on(tool.execute(
            &call(),
            &json!({}),
            &PendingHttpRequests::default(),
            || true,
        ))
        .result;
        assert_eq!(result.is_error, large);
        assert!(
            result
                .content
                .contains(if large { "size limit" } else { "done" })
        );
        server.assert_request_count(4);
    }
}

#[test]
fn registry_withdrawal_closes_pending_authorization_without_disconnecting_other_turns() {
    let (server, _, tool) = setup(true, false, vec![Value::Null]);
    let registry = snapshot(&tool);
    let call = call();
    let args = json!({});
    let mut pending =
        Box::pin(tool.execute(&call, &args, &registry.pending_http_requests, || true));
    assert!(pending.as_mut().now_or_never().is_none());
    registry.invalidate();
    assert_eq!(server.closed.lock().unwrap().len(), 4);
    assert!(block_on(pending).result.is_error);
    assert!(tool.is_current());
    server.assert_request_count(4);
}

fn snapshot(tool: &Arc<McpTool>) -> Arc<crate::agent::tool_registry::TurnToolRegistry> {
    use crate::agent::tool_registry::{ToolBinding, ToolRegistration, TurnToolRegistry};
    TurnToolRegistry::new(
        vec![ToolRegistration {
            binding: ToolBinding::Mcp { tool: tool.clone() },
            capabilities: vec![],
            interactive: false,
        }],
        Default::default(),
    )
    .unwrap()
}

#[test]
fn revoking_one_reconnect_keeps_the_other_registry_live() {
    let (server, _, tool) = setup(true, false, vec![Value::Null, json!("lost reply")]);
    let first = snapshot(&tool);
    let other = snapshot(&tool);
    server.pause_reconnect();
    let call = call();
    let args = json!({});
    let mut ongoing = Box::pin(tool.execute(&call, &args, &other.pending_http_requests, || true));
    let mut reconnect = Box::pin(tool.execute(&call, &args, &first.pending_http_requests, || true));
    assert!(ongoing.as_mut().now_or_never().is_none());
    assert!(reconnect.as_mut().now_or_never().is_none());
    first.invalidate();
    assert!(block_on(reconnect).result.is_error);
    assert_eq!(other.inventory().len(), 1);
    assert!(ongoing.as_mut().now_or_never().is_none());
    other.invalidate();
    assert!(block_on(ongoing).result.is_error);
}

#[test]
fn mixed_content_renders_in_order_and_malformed_blocks_reject_the_whole_result() {
    let audio = json!({"type":"audio", "mimeType":"audio/wav", "data":"YQ=="});
    let link = json!({"type":"resource_link", "name":"Notes", "uri":"file:///notes"});
    let malformed = json!({"type":"image", "mimeType":"image/png"});
    let replies = vec![
        json!({"content":[audio, link]}),
        json!({"content":[link, malformed]}),
    ];
    let (server, _, tool) = setup(true, false, replies);
    let execute = || {
        block_on(
            tool.execute(&call(), &json!({}), &PendingHttpRequests::default(), || {
                true
            }),
        )
        .result
    };
    let first = execute();
    assert_eq!(
        serde_json::from_str::<Value>(&first.content).unwrap()["result"]["output"],
        "[Audio: audio/wav, 4 chars base64]\n[Resource link: Notes (file:///notes)]"
    );
    let second = execute();
    assert!(second.is_error);
    assert_eq!(second.content, r#"{"errors":["Invalid MCP tool content"]}"#);
    server.assert_request_count(5);
}
