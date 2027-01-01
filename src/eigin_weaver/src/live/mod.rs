//! Terminal viewer for tracks, Goals & Plan and local tasks.
mod command;
mod direction;
mod input;
mod model;
mod observe;
mod outbox;
mod plan;
mod recovery;
mod replies;
mod terminal;
mod view;
mod workers;

#[cfg(test)]
mod tests;

pub(crate) use command::{HELP, Inputs};
pub(crate) use terminal::dashboard;
pub(crate) use workers::roster;
