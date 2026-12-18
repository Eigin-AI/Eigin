//! Reusable MCP connections with generation-bound tool handles.
mod content;
mod protocol;
mod response;
mod schema;
#[cfg(test)]
mod tests;

mod session;
mod tool;
pub use schema::{mcp_namespace, mcp_tool_name};
use session::Client;
pub use session::{McpError, McpSession};
pub use tool::McpTool;

#[cfg(test)]
pub(crate) use tests::expiring_tool;
