use super::{Connection, Error};
use eigin_sdk::{
    agent::{CallPermission, tool_registry::*},
    http::DefaultHttpTransport,
    inference::InferenceToolDefinition,
    relay::RelayApiClient,
};
use std::{collections::HashMap, sync::Arc};

pub(super) const PRINT: &str = "print";
const SEARCH: &str = "web_search";

pub(super) async fn registry(
    connection: &Connection,
    names: Vec<String>,
    mcp_url: Option<String>,
) -> Result<Option<Arc<TurnToolRegistry>>, Error> {
    if names.is_empty() {
        return Ok(None);
    }
    let remote = if names.iter().any(|name| name.starts_with("mcp__cli__")) {
        discover(mcp_url.ok_or("MCP tools require --mcp-url")?).await?
    } else {
        HashMap::new()
    };
    let mut grants = GrantContext::default();
    let mut registrations = Vec::new();
    for name in names {
        let binding = match name.as_str() {
            PRINT => print_binding(),
            SEARCH => search_binding(connection)?,
            _ => ToolBinding::Mcp {
                tool: remote
                    .get(&name)
                    .cloned()
                    .ok_or_else(|| format!("Unknown tool: {name}"))?,
            },
        };
        let discovered = matches!(binding, ToolBinding::Mcp { .. });
        let permissions = if discovered {
            &mut grants.discovered
        } else {
            &mut grants.built_in
        };
        permissions.insert(name.clone(), CallPermission::Always);
        registrations.push(ToolRegistration {
            binding,
            capabilities: vec![GrantCapability {
                key: name,
                default_permission: CallPermission::Ask,
                user_configurable: true,
                discovered,
            }],
            interactive: false,
        });
    }
    Ok(Some(TurnToolRegistry::new(registrations, grants)?))
}

async fn discover(endpoint: String) -> Result<HashMap<String, Arc<McpTool>>, Error> {
    let session = McpSession::new(
        endpoint,
        "cli".into(),
        Box::new(DefaultHttpTransport::new()?),
        false,
    );
    let tools = session
        .discover()
        .await
        .map_err(|_| "MCP discovery failed")?;
    Ok(tools
        .into_iter()
        .map(|tool| (tool.definition().name, tool))
        .collect())
}

fn print_binding() -> ToolBinding {
    ToolBinding::Host {
        handle: PRINT.into(),
        definition: InferenceToolDefinition {
            name: PRINT.into(),
            description: "Print a fixed acknowledgement to the terminal. Takes no arguments."
                .into(),
            parameters_json: r#"{"type":"object","properties":{},"additionalProperties":false}"#
                .into(),
        },
    }
}

fn search_binding(connection: &Connection) -> Result<ToolBinding, Error> {
    let config = connection.relay_config(true)?;
    let client = RelayApiClient::new(config.base_url, config.relay_key)?;
    let tool = SearchTool::new(client, Box::new(DefaultHttpTransport::new()?), None, false);
    Ok(ToolBinding::Sdk {
        tool: SdkTool::WebSearch { tool },
    })
}
