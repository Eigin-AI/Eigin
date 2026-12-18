use crate::inference::InferenceToolDefinition;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use unicode_segmentation::UnicodeSegmentation;

/// Sanitizes whole characters so persisted Swift keys keep their original UTF-8 bytes.
#[uniffi::export]
pub fn mcp_namespace(name: &str) -> String {
    name.to_lowercase()
        .replace(' ', "_")
        .graphemes(true)
        .filter(|g| *g == "_" || g.chars().next().is_some_and(char::is_alphanumeric))
        .collect()
}

/// Derives a model-safe name for both live and cached MCP tools.
#[uniffi::export]
pub fn mcp_tool_name(namespace: &str, remote: &str) -> String {
    let namespace = mcp_namespace(namespace);
    let original = format!("mcp__{namespace}__{remote}");
    let safe: String = original
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.len() <= 64 && safe == original {
        return safe;
    }
    let hash = format!("{:x}", Sha256::digest(original.as_bytes()));
    format!("{:.47}_{}", safe, &hash[..16])
}

pub(super) fn definition(namespace: &str, tool: &Value) -> InferenceToolDefinition {
    let remote = tool["name"].as_str().expect("validated tool name");
    let schema = &tool["inputSchema"];
    let mut parameters = json!({"type":"object", "properties":{}});
    if let Some(properties) = schema["properties"].as_object() {
        for (key, value) in properties {
            parameters["properties"][key] = property(value);
        }
    }
    if let Some(required) = strings(&schema["required"]).filter(|v| !v.is_empty()) {
        parameters["required"] = json!(required);
    }
    InferenceToolDefinition {
        name: mcp_tool_name(namespace, remote),
        description: tool["description"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("MCP tool: {remote}")),
        parameters_json: parameters.to_string(),
    }
}

fn strings(value: &Value) -> Option<Vec<&str>> {
    Some(value.as_array()?.iter().filter_map(Value::as_str).collect())
}

fn property(value: &Value) -> Value {
    let kind = value["type"].as_str().unwrap_or("string");
    let description = value["description"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("No description provided.");
    let mut result = json!({"type":kind, "description":description});
    if let Some(values) = strings(&value["enum"]) {
        result["enum"] = json!(values);
    }
    if kind == "array" {
        result["items"] = json!({"type":value["items"]["type"].as_str().unwrap_or("string")});
    }
    result
}

#[cfg(test)]
#[test]
fn persisted_keys_preserve_composed_and_decomposed_server_bytes() {
    assert_eq!(
        mcp_tool_name("Café", "read"),
        "mcp__caf___read_6932e24eb728d1f8"
    );
    assert_eq!(
        mcp_tool_name("Cafe\u{301}", "read"),
        "mcp__cafe___read_0e8b70db4591fded"
    );
}
