//! Local answers to exact task questions, independent of the watcher.
mod cli;
mod pickup;
mod question;
mod store;

pub(crate) use cli::Command;
pub(crate) use question::{Question, private_text};
pub(crate) use store::Book;
