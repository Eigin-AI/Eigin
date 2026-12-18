use super::super::{McpSession, McpTool};
use crate::http::{HttpBodyChunkCallback, HttpRequest, HttpResponseHead, HttpResponseHeadCallback};
use crate::{http::HttpTransport, inference::InferenceToolCall};
use futures::executor::block_on;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Server {
    pub(super) requests: Mutex<Vec<HttpRequest>>,
    bodies: Mutex<HashMap<u64, Vec<u8>>>,
    calls: Mutex<VecDeque<Value>>,
    pub(super) closed: Mutex<Vec<u64>>,
    change_schema: bool,
    pause_reconnect: std::sync::atomic::AtomicBool,
}

pub(super) fn body(request: &HttpRequest) -> Value {
    serde_json::from_slice(&request.body).unwrap()
}

struct Adapter(Arc<Server>);

impl Server {
    pub(super) fn pause_reconnect(&self) {
        self.pause_reconnect
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn waiting_for_reconnect(&self, attempt: usize) -> bool {
        attempt > 1
            && self
                .pause_reconnect
                .load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(super) fn assert_request_count(&self, expected: usize) {
        assert_eq!(self.requests.lock().unwrap().len(), expected);
    }
}

impl HttpTransport for Adapter {
    fn start_request(
        &self,
        id: u64,
        request: HttpRequest,
        completion: Arc<HttpResponseHeadCallback>,
    ) {
        let rpc = body(&request);
        assert_eq!(request.url, "https://example.test/mcp");
        assert_eq!(request.method, "POST");
        assert_eq!(rpc["jsonrpc"], "2.0");
        let method = rpc["method"].as_str().unwrap();
        let mut requests = self.0.requests.lock().unwrap();
        requests.push(request);
        let attempt = requests
            .iter()
            .filter(|r| body(r)["method"] == "initialize")
            .count();
        let mut headers = session_headers(requests.last().unwrap(), method, attempt);
        drop(requests);
        if method == "initialize" && self.0.waiting_for_reconnect(attempt) {
            return;
        }
        let result = match method {
            "initialize" => {
                json!({"protocolVersion":"2025-03-26", "instructions":format!("v{attempt}")})
            }
            "notifications/initialized" => {
                assert!(rpc.get("id").is_none());
                completion.succeed(HttpResponseHead {
                    status: 202,
                    headers,
                });
                return;
            }
            "tools/list" => json!({"tools":[{"name":"run.it", "inputSchema":{
                "properties":{"x":{"type":"array","enum":[1,"a"],"description":""}},
                "required":["x",42], "additionalProperties": self.0.change_schema && attempt > 1
            }}]}),
            "tools/call" => {
                let next = self
                    .0
                    .calls
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("unexpected replay");
                if next.is_null() {
                    return;
                }
                if let Some(reason) = next.as_str() {
                    completion.fail(reason.into());
                    return;
                }
                next
            }
            _ => panic!("unexpected method"),
        };
        let response = json!({"jsonrpc":"2.0", "id":rpc["id"], "result":result});
        let bytes = response_bytes(method, &result, response, &mut headers);
        self.0.bodies.lock().unwrap().insert(id, bytes);
        completion.succeed(HttpResponseHead {
            status: 200,
            headers,
        });
    }

    fn read(&self, id: u64, completion: Arc<HttpBodyChunkCallback>) {
        completion.succeed(self.0.bodies.lock().unwrap().remove(&id));
    }

    fn close(&self, id: u64) {
        self.0.closed.lock().unwrap().push(id);
    }
}

fn session_headers(request: &HttpRequest, method: &str, attempt: usize) -> HashMap<String, String> {
    let mut headers = HashMap::new();
    if method == "initialize" {
        assert!(!request.headers.contains_key("Mcp-Session-Id"));
        headers.insert("mcp-session-id".into(), attempt.to_string());
    } else {
        let sent = &request.headers;
        assert_eq!(sent["Mcp-Session-Id"], attempt.to_string());
        assert_eq!(sent["MCP-Protocol-Version"], "2025-03-26");
    }
    headers
}

fn response_bytes(
    method: &str,
    result: &Value,
    response: Value,
    headers: &mut HashMap<String, String>,
) -> Vec<u8> {
    if method == "tools/call" && result["stream"] == true {
        headers.insert(
            "content-type".into(),
            "Text/Event-Stream; charset=utf-8".into(),
        );
        let json = response.to_string().replacen(',', ",\r\ndata: ", 1);
        format!(":comment\r\ndata: {json}\r\n\r\n").into_bytes()
    } else if method == "tools/call" && result["oversize"] == true {
        vec![0; 8 * 1024 * 1024 + 1]
    } else {
        response.to_string().into_bytes()
    }
}

pub(super) fn setup(
    retry: bool,
    change_schema: bool,
    calls: Vec<Value>,
) -> (Arc<Server>, Arc<McpSession>, Arc<McpTool>) {
    let server = Arc::new(Server {
        calls: Mutex::new(calls.into()),
        change_schema,
        ..Server::default()
    });
    let session = McpSession::new(
        "https://example.test/mcp".into(),
        "Test Box!".into(),
        Box::new(Adapter(server.clone())),
        retry,
    );
    let tool = block_on(session.discover()).unwrap().remove(0);
    (server, session, tool)
}

pub(super) fn call() -> InferenceToolCall {
    InferenceToolCall {
        id: "abc".into(),
        name: "mcp__test_box__run_it_e821ec3cf5874a4f".into(),
        ..Default::default()
    }
}

pub(crate) fn expiring_tool() -> Arc<McpTool> {
    setup(false, false, vec![json!("lost reply")]).2
}
