use super::super::{accept, read_request};
use serde_json::{Value, json};
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
};

pub(super) struct Endpoint(TcpListener);

impl Endpoint {
    pub(super) fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    pub(super) fn url(&self) -> String {
        format!("http://{}", self.0.local_addr().unwrap())
    }

    pub(super) fn request(&self, path: &str) -> (TcpStream, String, Value) {
        let mut socket = accept(&self.0);
        let (headers, body) = read_request(&mut socket);
        assert!(headers.starts_with(&format!("{path} HTTP/")), "{headers}");
        let body = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap()
        };
        (socket, headers.to_lowercase(), body)
    }

    pub(super) fn assert_idle(&self) {
        assert_eq!(
            self.0.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

pub(super) fn respond(mut socket: TcpStream, headers: &str, body: &str) {
    let status = if body.is_empty() {
        "202 Accepted"
    } else {
        "200 OK"
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\n{headers}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

pub(super) fn rpc(mcp: &Endpoint, method: &str, result: Value) -> Value {
    let (socket, headers, body) = mcp.request("POST /mcp");
    assert!(!headers.contains("authorization:"));
    assert!(!headers.contains("x-eigin-key:"));
    assert_eq!(body["jsonrpc"], "2.0");
    assert_eq!(body["method"], method);
    if method != "initialize" {
        assert!(headers.contains("mcp-session-id: test-session\r\n"));
    }
    let response = if method == "notifications/initialized" {
        assert!(body.get("id").is_none());
        String::new()
    } else {
        json!({"jsonrpc":"2.0", "id":body["id"], "result":result}).to_string()
    };
    respond(
        socket,
        "Content-Type: application/json\r\nMcp-Session-Id: test-session",
        &response,
    );
    body["params"].clone()
}

pub(super) fn discover(mcp: &Endpoint) {
    rpc(
        mcp,
        "initialize",
        json!({
            "protocolVersion":"2025-06-18", "capabilities":{"tools":{}},
            "serverInfo":{"name":"fixture", "version":"1"}
        }),
    );
    rpc(mcp, "notifications/initialized", Value::Null);
    rpc(
        mcp,
        "tools/list",
        json!({"tools":[
            {"name":"count", "description":"Count items", "inputSchema":{
                "type":"object", "properties":{"items":{"type":"integer"}}, "required":["items"]
            }},
            {"name":"unused", "inputSchema":{"type":"object","properties":{}}}
        ]}),
    );
}

pub(super) fn chat(relay: &Endpoint, delta: Value, finish: &str) -> Value {
    let (socket, headers, request) = relay.request("POST /v1/chat/completions");
    assert!(headers.contains("authorization: bearer test-wallet\r\n"));
    assert!(headers.contains("x-eigin-key: test-relay-key\r\n"));
    let event = json!({"choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
    respond(
        socket,
        "Content-Type: text/event-stream",
        &format!("data: {event}\n\ndata: [DONE]\n\n"),
    );
    request
}
