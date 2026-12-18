#[path = "turn/endpoints.rs"]
mod endpoints;
use super::{CliProcess, TIMEOUT};
use endpoints::{Endpoint, chat, discover, respond, rpc};
use serde_json::{Value, json};
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TOOLS: [&str; 3] = ["print", "web_search", "mcp__cli__count"];

fn batch() -> Value {
    let args = [
        json!({}),
        json!({"query":"private-query"}),
        json!({"items":17}),
    ];
    let calls: Vec<_> = TOOLS
        .iter()
        .enumerate()
        .map(|(index, name)| {
            json!({
                "index":index, "id":format!("call_{index}"), "type":"function",
                "function":{"name":name, "arguments":args[index].to_string()}
            })
        })
        .collect();
    json!({"tool_calls":calls})
}

fn assert_results(request: Value) {
    let messages = request["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[1]["tool_calls"].as_array().unwrap().len(), 3);
    for (index, result) in messages[2..].iter().enumerate() {
        assert_eq!(result["role"], "tool");
        assert_eq!(result["tool_call_id"], format!("call_{index}"));
    }
    assert_eq!(messages[2]["content"], "Printed.");
    let search: Value = serde_json::from_str(messages[3]["content"].as_str().unwrap()).unwrap();
    assert_eq!(search["result"]["content"], "search-result");
    assert!(
        messages[4]["content"]
            .as_str()
            .unwrap()
            .contains("remote-result")
    );
}

fn command(relay: &Endpoint) -> Command {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_eigin"));
    cli.args([
        "experimental",
        "turn",
        "--provider",
        "eigin-relay",
        "--base-url",
        &relay.url(),
        "--relay-key-env",
        "TEST_KEY",
        "--credit-token-env",
        "TEST_WALLET",
        "--model",
        "test",
        "--prompt",
        "hi",
    ])
    .env("TEST_KEY", "test-relay-key")
    .env("TEST_WALLET", "test-wallet")
    .env("NO_PROXY", "127.0.0.1")
    .env("no_proxy", "127.0.0.1")
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    cli
}

fn assert_output(mut cli: CliProcess, success: bool, stdout: &str, stderr: &str) {
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        if let Some(status) = cli.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "turn did not finish");
        thread::sleep(Duration::from_millis(5));
    };
    let mut error = String::new();
    cli.0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut error)
        .unwrap();
    assert_eq!(status.success(), success, "{error}");
    assert_eq!(error, stderr);
    let mut answer = String::new();
    cli.0
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut answer)
        .unwrap();
    assert_eq!(answer, stdout);
}

#[test]
fn turn_replays_native_search_and_mcp_results_in_call_order() {
    let relay = Endpoint::new();
    let mcp = Endpoint::new();
    let cli = CliProcess(
        command(&relay)
            .args(["--mcp-url", &format!("{}/mcp", mcp.url()), "--tools"])
            .args(TOOLS)
            .spawn()
            .unwrap(),
    );
    discover(&mcp);
    let first = chat(&relay, batch(), "tool_calls");
    let names: Vec<_> = first["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, TOOLS);
    let (socket, headers, _) = relay.request("GET /v1/search?q=private-query");
    assert!(headers.contains("x-eigin-key: test-relay-key\r\n"));
    assert!(!headers.contains("authorization:"));
    respond(socket, "Content-Type: text/plain", "search-result");
    let params = rpc(
        &mcp,
        "tools/call",
        json!({"content":[{"type":"text","text":"remote-result"}]}),
    );
    assert_eq!(params["name"], "count");
    assert_eq!(params["arguments"], json!({"items":17}));
    assert_results(chat(&relay, json!({"content":"final answer"}), "stop"));
    assert_output(cli, true, "final answer\n", "print called\n");
    relay.assert_idle();
    mcp.assert_idle();
}

#[test]
fn turn_offers_no_tools_by_default() {
    let relay = Endpoint::new();
    let cli = CliProcess(command(&relay).spawn().unwrap());
    let first = chat(&relay, json!({"content":"final answer"}), "stop");
    assert!(first.get("tools").is_none());
    assert_output(cli, true, "final answer\n", "");
}

#[test]
fn print_only_skips_discovery_and_other_registrations() {
    let relay = Endpoint::new();
    let mcp = Endpoint::new();
    let cli = CliProcess(
        command(&relay)
            .args(["--tools", "print", "--mcp-url", &mcp.url()])
            .spawn()
            .unwrap(),
    );
    let first = chat(&relay, json!({"content":"final answer"}), "stop");
    assert_eq!(first["tools"].as_array().unwrap().len(), 1);
    assert_eq!(first["tools"][0]["function"]["name"], "print");
    assert_output(cli, true, "final answer\n", "");
    mcp.assert_idle();
}

#[test]
fn turn_rejects_unknown_tools_before_inference() {
    let relay = Endpoint::new();
    let cli = CliProcess(
        command(&relay)
            .args(["--tools", "print", "missing"])
            .spawn()
            .unwrap(),
    );
    assert_output(cli, false, "", "Unknown tool: missing\n");
    relay.assert_idle();
}
