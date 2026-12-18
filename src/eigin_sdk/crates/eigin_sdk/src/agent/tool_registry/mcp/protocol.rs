use super::{Client, McpError, schema};
use crate::agent::tool_registry::PendingHttpRequests;
use crate::clock;
use crate::http::{HttpRequest, HttpResponseHead, HttpTransportError};
use futures_util::future::{Either, select};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, atomic::Ordering};
use std::time::Duration;

const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Default)]
struct Protocol {
    generation: u64,
    version: Option<String>,
    session_id: Option<String>,
}

pub(super) struct Connection {
    protocol: Protocol,
    pub(super) instructions: Option<String>,
    pub(super) tools: Vec<Arc<Value>>,
}

fn failed(reason: impl Into<String>) -> McpError {
    McpError::Failed {
        reason: reason.into(),
    }
}

impl From<HttpTransportError> for McpError {
    fn from(error: HttpTransportError) -> Self {
        match error {
            HttpTransportError::CredentialsUnavailable => Self::CredentialsUnavailable,
            HttpTransportError::Failed { reason, code, .. } => request_error(code, &reason),
            HttpTransportError::Cancelled | HttpTransportError::Busy => Self::Cancelled,
        }
    }
}

fn request_error(code: Option<i64>, reason: &str) -> McpError {
    let message = reason.to_ascii_lowercase();
    match code {
        Some(-999 | -32800) => McpError::Cancelled,
        Some(-1001) => McpError::Timeout,
        _ if message.contains("cancel") || message.contains("aborterror") => McpError::Cancelled,
        _ if message.contains("timeout") || message.contains("timed out") => McpError::Timeout,
        _ => failed(reason),
    }
}

fn header<'a>(head: &'a HttpResponseHead, key: &str) -> Option<&'a str> {
    head.headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

impl Protocol {
    fn headers(&self) -> HashMap<String, String> {
        let mut headers = HashMap::from([
            ("Content-Type".into(), "application/json".into()),
            (
                "Accept".into(),
                "application/json, text/event-stream".into(),
            ),
        ]);
        if let Some(version) = &self.version {
            headers.insert("MCP-Protocol-Version".into(), version.clone());
        }
        if let Some(id) = &self.session_id {
            headers.insert("Mcp-Session-Id".into(), id.clone());
        }
        headers
    }
}

impl Client {
    pub(super) async fn connect(
        &self,
        generation: u64,
        scope: &PendingHttpRequests,
    ) -> Result<Connection, McpError> {
        let endpoint = url::Url::parse(&self.endpoint).map_err(|_| McpError::InvalidUrl)?;
        let has_credentials = !endpoint.username().is_empty() || endpoint.password().is_some();
        if !matches!(endpoint.scheme(), "http" | "https") || has_credentials {
            return Err(McpError::InvalidUrl);
        }
        let timeout = clock::sleep_until(clock::now() + Duration::from_secs(8));
        match select(
            Box::pin(timeout),
            Box::pin(self.handshake(generation, scope)),
        )
        .await
        {
            Either::Left(_) => Err(McpError::Timeout),
            Either::Right((result, _)) => result,
        }
    }

    async fn handshake(
        &self,
        generation: u64,
        scope: &PendingHttpRequests,
    ) -> Result<Connection, McpError> {
        let params = json!({
            "protocolVersion": VERSIONS[0], "capabilities": {},
            "clientInfo": {"name":"Eigin", "version":"1.0.0"}
        });
        let initial = Protocol {
            generation,
            ..Default::default()
        };
        let (head, init) = self.request(&initial, "initialize", &params, scope).await?;
        let protocol = Protocol::negotiated(generation, &head, &init)?;

        self.request(&protocol, "notifications/initialized", &json!({}), scope)
            .await?;
        let (_, list) = self
            .request(&protocol, "tools/list", &json!({}), scope)
            .await?;
        let tools = self.validate_tools(&list)?;

        Ok(Connection {
            protocol,
            instructions: init["instructions"].as_str().map(str::to_owned),
            tools,
        })
    }

    fn validate_tools(&self, list: &Value) -> Result<Vec<Arc<Value>>, McpError> {
        let tools = list["tools"]
            .as_array()
            .ok_or_else(|| failed("Invalid tool list"))?;
        let mut names = HashSet::new();
        for tool in tools {
            let name = tool["name"]
                .as_str()
                .filter(|n| !n.trim().is_empty())
                .ok_or_else(|| failed("Invalid tool name"))?;
            if !names.insert(schema::mcp_tool_name(&self.namespace, name)) {
                return Err(failed("Duplicate tool name"));
            }
        }
        Ok(tools.iter().cloned().map(Arc::new).collect())
    }

    pub(super) async fn call(
        &self,
        connection: &Connection,
        params: &Value,
        scope: &PendingHttpRequests,
    ) -> Result<Value, McpError> {
        let (_, result) = self
            .request(&connection.protocol, "tools/call", params, scope)
            .await?;
        Ok(result)
    }

    async fn request(
        &self,
        protocol: &Protocol,
        method: &str,
        params: &Value,
        scope: &PendingHttpRequests,
    ) -> Result<(HttpResponseHead, Value), McpError> {
        let mut body = json!({"jsonrpc":"2.0", "method":method, "params":params});
        let notification = method == "notifications/initialized";
        if !notification {
            body["id"] = self.next_id.fetch_add(1, Ordering::Relaxed).into();
        }
        let operation = self.operation(protocol.generation, |active| {
            method != "tools/call" || active.is_some_and(|c| std::ptr::eq(&c.protocol, protocol))
        })?;
        if !scope.track(&operation) {
            return Err(McpError::Cancelled);
        }
        let head = operation
            .send(HttpRequest {
                url: self.endpoint.clone(),
                method: "POST".into(),
                headers: protocol.headers(),
                body: body.to_string().into_bytes(),
            })
            .await?;
        match head.status {
            200..=299 if notification => return Ok((head, Value::Null)),
            200..=299 => (),
            401 | 403 => return Err(McpError::AuthExpired),
            408 | 504 => return Err(McpError::Timeout),
            status => return Err(failed(format!("HTTP {status}"))),
        }
        let event_stream = header(&head, "Content-Type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"));
        let reply = super::response::read(&operation, event_stream, &body["id"]).await?;
        Ok((head, response(reply, &body["id"])?))
    }
}

fn response(mut reply: Value, id: &Value) -> Result<Value, McpError> {
    if reply["jsonrpc"] != "2.0" || reply["id"] != *id {
        return Err(failed("Unexpected JSON-RPC response"));
    }
    if let Some(error) = reply.get("error") {
        return Err(request_error(
            error["code"].as_i64(),
            error["message"].as_str().unwrap_or("JSON-RPC error"),
        ));
    }
    if !reply["result"].is_object() {
        return Err(failed("Missing JSON-RPC result"));
    }
    Ok(reply["result"].take())
}

impl Protocol {
    fn negotiated(
        generation: u64,
        head: &HttpResponseHead,
        init: &Value,
    ) -> Result<Self, McpError> {
        let version = init["protocolVersion"]
            .as_str()
            .filter(|v| VERSIONS.contains(v))
            .ok_or_else(|| failed("Unsupported MCP protocol version"))?;
        let session_id = header(head, "Mcp-Session-Id");
        if session_id.is_some_and(|id| id.is_empty() || !id.bytes().all(|b| b.is_ascii_graphic())) {
            return Err(failed("Invalid MCP session ID"));
        }
        Ok(Self {
            generation,
            version: Some(version.into()),
            session_id: session_id.map(str::to_owned),
        })
    }
}
