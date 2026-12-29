//! One local Weaver conversation. Only the interactive viewer can accept wording.
mod cli;
mod exchange;
mod source;
mod store;
mod text;
mod thread;

pub(crate) use cli::Command;
pub(crate) use source::Source;
pub(crate) use text::{MAX_TEXT, plain_text};
pub(crate) use thread::{Discussion, Round, Status};
