use super::McpError;
use crate::{http::HttpOperation, inference::SseBuffer};
use serde_json::Value;

const MAX_BYTES: usize = 8 * 1024 * 1024;

/// Bound each POST before decoding; SSE can finish before the server closes its stream.
pub(super) async fn read(
    operation: &HttpOperation,
    stream: bool,
    id: &Value,
) -> Result<Value, McpError> {
    let mut remaining = MAX_BYTES;
    let mut bytes = Vec::new();
    let mut lines = SseBuffer::default();
    while let Some(chunk) = operation.read().await? {
        remaining = remaining
            .checked_sub(chunk.len())
            .ok_or(McpError::ResponseTooLarge)?;
        if !stream {
            bytes.extend(chunk);
            continue;
        }
        lines.push(chunk).map_err(|_| McpError::ResponseTooLarge)?;
        while let Some(line) = lines.line().map_err(|_| McpError::ResponseTooLarge)? {
            if let Some(reply) = event_line(&line, &mut bytes, id) {
                return Ok(reply);
            }
        }
    }
    if stream && let Some(reply) = event_line(&lines.remaining(), &mut bytes, id) {
        return Ok(reply);
    }
    serde_json::from_slice(&bytes).map_err(|_| McpError::Failed {
        reason: "Invalid JSON-RPC response".into(),
    })
}

fn event_line(line: &[u8], data: &mut Vec<u8>, id: &Value) -> Option<Value> {
    if line.is_empty() {
        let reply = serde_json::from_slice::<Value>(data).ok();
        data.clear();
        return reply.filter(|reply| reply["id"] == *id);
    }
    if let Some(value) = line.strip_prefix(b"data:") {
        data.extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
        data.push(b'\n');
    }
    None
}
