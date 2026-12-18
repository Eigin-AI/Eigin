use super::McpError;
use crate::inference::local::LocalToolResult;
use serde_json::{Value, json};
use unicode_segmentation::UnicodeSegmentation;

const OUTPUT_LIMIT: usize = 20_000;

pub(super) fn render(id: &str, result: Result<Value, McpError>) -> LocalToolResult {
    let output = result
        .map_err(|e| e.to_string())
        .and_then(|value| text(&value));
    let is_error = output.is_err();
    let envelope = match output {
        Err(message) => json!({"errors":[message]}),
        Ok(output) => success(output),
    };
    LocalToolResult {
        tool_call_id: id.into(),
        // Foundation's sorted JSON envelope also escapes forward slashes.
        content: envelope.to_string().replace('/', "\\/"),
        is_error,
    }
}

fn success(mut output: String) -> Value {
    let count = output.graphemes(true).count();
    if count <= OUTPUT_LIMIT {
        return json!({"result":{"output":output}});
    }
    let (end, _) = output.grapheme_indices(true).nth(OUTPUT_LIMIT).unwrap();
    output.truncate(end);
    json!({"result":{"output":output}, "warnings":[format!("Output truncated from {count} to {OUTPUT_LIMIT} characters.")]})
}

fn text(value: &Value) -> Result<String, String> {
    let blocks = value["content"]
        .as_array()
        .ok_or("Invalid MCP tool content")?;
    let text = blocks
        .iter()
        .map(|value| ContentBlock::parse(value).map(ContentBlock::render))
        .collect::<Option<Vec<_>>>()
        .ok_or("Invalid MCP tool content")?
        .join("\n");
    if value["isError"] == true {
        Err(text)
    } else {
        Ok(text)
    }
}

enum ContentBlock<'a> {
    Text(&'a str),
    Image(Media<'a>),
    Audio(Media<'a>),
    ResourceLink {
        name: &'a str,
        uri: &'a str,
    },
    Resource {
        uri: &'a str,
        mime: Option<&'a str>,
        text: Option<&'a str>,
        blob: Option<&'a str>,
        meta: &'a Value,
    },
}

impl<'a> ContentBlock<'a> {
    fn parse(value: &'a Value) -> Option<Self> {
        Some(match value["type"].as_str()? {
            "text" => Self::Text(value["text"].as_str()?),
            "image" => Self::Image(Media::parse(value)?),
            "audio" => Self::Audio(Media::parse(value)?),
            "resource_link" => Self::ResourceLink {
                name: value["name"].as_str()?,
                uri: value["uri"].as_str()?,
            },
            "resource" => Self::resource(&value["resource"])?,
            _ => return None,
        })
    }

    fn resource(value: &'a Value) -> Option<Self> {
        Some(Self::Resource {
            uri: value["uri"].as_str()?,
            mime: value["mimeType"].as_str(),
            text: value["text"].as_str(),
            blob: value["blob"].as_str(),
            meta: &value["_meta"],
        })
    }

    fn render(self) -> String {
        match self {
            Self::Text(text) => text.into(),
            Self::Image(media) => media.render("Image"),
            Self::Audio(media) => media.render("Audio"),
            Self::ResourceLink { name, uri } => format!("[Resource link: {name} ({uri})]"),
            Self::Resource {
                uri,
                mime,
                text,
                blob,
                meta,
            } => format!(
                "[Resource: Content(uri: {}, mimeType: {}, text: {}, blob: {}, _meta: {})]",
                quoted(uri),
                optional(mime),
                optional(text),
                optional(blob),
                metadata(meta)
            ),
        }
    }
}

struct Media<'a> {
    mime: &'a str,
    data: &'a str,
}

impl<'a> Media<'a> {
    fn parse(value: &'a Value) -> Option<Self> {
        Some(Self {
            mime: value["mimeType"].as_str()?,
            data: value["data"].as_str()?,
        })
    }

    fn render(self, kind: &str) -> String {
        let length = self.data.graphemes(true).count();
        format!("[{kind}: {}, {length} chars base64]", self.mime)
    }
}

fn optional(value: Option<&str>) -> String {
    value.map_or_else(|| "nil".into(), |s| format!("Optional({})", quoted(s)))
}

// Resource.Content used Swift reflection, whereas each MCP.Value supplied its own description.
fn quoted(text: &str) -> String {
    format!("{text:?}").replace('\'', "\\'")
}

fn metadata(value: &Value) -> String {
    if !value.is_object() {
        return "nil".into();
    }
    format!("Optional(MCP.Metadata(fields: {}))", description(value))
}

fn description(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        Value::Array(values) => {
            let entries = values.iter().map(description).collect::<Vec<_>>();
            format!("[{}]", entries.join(", "))
        }
        Value::Object(map) if map.is_empty() => "[:]".into(),
        Value::Object(map) => {
            let fields = map
                .iter()
                .map(|(key, item)| format!("{}: {}", quoted(key), description(item)))
                .collect::<Vec<_>>();
            format!("[{}]", fields.join(", "))
        }
    }
}
