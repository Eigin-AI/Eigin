use super::super::*;
use crate::{
    http::{HttpBodyChunkCallback, HttpRequest, HttpResponseHead, HttpResponseHeadCallback},
    screening::prepare_tool_screening,
};
use futures::executor::block_on;
use std::sync::Mutex;

struct Relay {
    expected: &'static str,
    status: u16,
    body: Mutex<Option<Vec<u8>>>,
}

impl HttpTransport for Relay {
    fn start_request(
        &self,
        _: u64,
        request: HttpRequest,
        completion: Arc<HttpResponseHeadCallback>,
    ) {
        assert_eq!(request.method, "GET");
        assert_eq!(
            request.url,
            format!("https://relay.test/v1/search?{}", self.expected)
        );
        assert_eq!(request.headers["X-Eigin-Key"], "fixture");
        completion.succeed(HttpResponseHead {
            status: self.status,
            headers: Default::default(),
        });
    }

    fn read(&self, _: u64, completion: Arc<HttpBodyChunkCallback>) {
        completion.succeed(self.body.lock().unwrap().take());
    }

    fn close(&self, _: u64) {}
}

fn tool(expected: &'static str, status: u16, body: &str, compact: bool) -> Arc<SearchTool> {
    let client = RelayApiClient::new("https://relay.test".into(), "fixture".into()).unwrap();
    let transport = Relay {
        expected,
        status,
        body: Mutex::new((!body.is_empty()).then(|| body.as_bytes().to_vec())),
    };
    SearchTool::new(client, Box::new(transport), Some("DK".into()), compact)
}

fn run(tool: &SearchTool, args: Value) -> (LocalToolResult, Option<ToolResultPolicy>) {
    let call = InferenceToolCall {
        id: "search".into(),
        kind: "function".into(),
        name: "web_search".into(),
        arguments: args.to_string(),
    };
    let output = block_on(tool.execute(&call, &args, &Default::default()));
    assert_eq!(output.0.tool_call_id, call.id);
    output
}

#[test]
fn forwards_original_query_and_focus_and_matches_swift_envelope() {
    let search = tool(
        "q=+caf%C3%A9+%26+tea+&region=DK&focus=recipes",
        200,
        r#"{"url":"https://example.org"}"#,
        false,
    );
    let (result, policy) = run(&search, json!({"query":" café & tea ", "focus":"recipes"}));
    assert!(!result.is_error);
    assert_eq!(
        result.content,
        r#"{"result":{"content":"{\"url\":\"https:\/\/example.org\"}","query":" café & tea "}}"#
    );
    let parts = prepare_tool_screening("test".into(), result, policy);
    assert_eq!(parts[0].origin, ToolPartOrigin::Unknown);
    assert_eq!(parts[1].origin, ToolPartOrigin::External);
    assert_eq!(parts[1].sources, ["relay:search"]);
    assert_eq!(parts[1].format, ToolFieldFormat::Json);
    assert_eq!(parts[1].text, r#"{"url":"https://example.org"}"#);
}

#[test]
fn compact_search_matches_captured_bytes_and_screens_cut_json_as_text() {
    let body = format!(
        "Larkspur Museum: the paper sculpture exhibit is on level two.\n\n{}",
        "ø".repeat(1600)
    );
    let search = tool("q=museum&region=DK", 200, &body, true);
    let (result, policy) = run(&search, json!({"query":"museum", "focus":false}));
    assert_eq!(
        result.content,
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../eigin_screening/tests/fixtures/tool-results/search.json"
        ))
    );
    let parts = prepare_tool_screening("test".into(), result, policy);
    assert_eq!(parts[1].format, ToolFieldFormat::PlainText);
    assert_eq!(parts[1].origin, ToolPartOrigin::External);
    assert_eq!(parts[2].id, "warnings[0]");
}

#[test]
fn full_context_preserves_wire_bytes_until_twenty_thousand_characters() {
    let wire: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../eigin_screening/tests/fixtures/tool-results/search-wire.json"
    )))
    .unwrap();
    let original = wire["result"]["content"].as_str().unwrap();
    let body = "ø".repeat(20_000);
    let over = format!("{body}x");
    for (response, expected, truncated) in [
        (original, original, false),
        (&body, &body, false),
        (&over, &body, true),
    ] {
        let search = tool("q=moon&region=DK", 200, response, false);
        let (result, _) = run(&search, json!({"query":"moon"}));
        let output: Value = serde_json::from_str(&result.content).unwrap();
        assert_eq!(output["result"]["content"], expected);
        assert_eq!(output.get("warnings").is_some(), truncated);
    }
}

#[test]
fn invalid_arguments_fail_before_network_access() {
    let search = tool("unexpected", 200, "", false);
    for (args, message) in [
        (json!([]), "Invalid JSON arguments"),
        (json!({}), "Missing or empty 'query' parameter"),
        (
            json!({"query": " \t"}),
            "Missing or empty 'query' parameter",
        ),
        (json!({"query": 1}), "Missing or empty 'query' parameter"),
    ] {
        let (result, _) = run(&search, args);
        assert!(result.is_error);
        assert_eq!(result.content, json!({"errors":[message]}).to_string());
    }
}

#[test]
fn relay_failures_return_only_fixed_system_messages() {
    for (status, phrase) in [
        (200, "unavailable right now"),
        (401, "unavailable right now"),
        (429, "at capacity"),
        (502, "temporarily unavailable"),
        (503, "temporarily unavailable"),
    ] {
        let body = if status == 200 {
            ""
        } else {
            r#"{"error":{"message":"private"}}"#
        };
        let search = tool("q=moon&region=DK", status, body, false);
        let (result, policy) = run(&search, json!({"query":"moon"}));
        assert!(result.is_error);
        assert!(result.content.contains(phrase));
        assert!(!result.content.contains("private"));
        let parts = prepare_tool_screening("test".into(), result, policy);
        assert_eq!(parts[0].origin, ToolPartOrigin::System);
    }
}
