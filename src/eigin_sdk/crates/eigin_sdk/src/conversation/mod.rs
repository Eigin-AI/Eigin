//! Prepare outgoing conversation messages and split assistant text for display.

mod attachments;
mod display;
mod equality;
mod hints;
mod preparation;
mod repair;
mod selection;
mod titles;
mod types;

pub use display::*;
pub use hints::{SystemHint, conversation_append_hint};
pub use preparation::conversation_prepare;
pub use selection::conversation_select;
pub use titles::*;
pub use types::*;

#[cfg(test)]
mod tests;

pub(crate) use equality::key as checkpoint_id_key;
pub(crate) use repair::INTERRUPTED as INTERRUPTED_TOOL_CONTENT;
