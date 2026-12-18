//! Complete transient chat turns with host-owned context, presentation, and tools.
use crate::agent::{CallGrant, tool_registry::TurnToolRegistry};
mod bindings;
mod driver;
mod failure;
mod host;
mod operation;
mod request;
mod running;
mod tools;
mod types;

pub use bindings::*;
pub use host::ChatTurnHost;
pub use operation::ChatTurn;
pub use running::ChatTurnFuture;
pub use tools::{InlineTurnTools, ToolCompletion, ToolExecution, ToolStatus};
pub use types::*;

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
use tests::test_registry;
