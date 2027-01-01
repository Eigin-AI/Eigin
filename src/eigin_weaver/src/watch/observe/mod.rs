//! Read-only observation of the external watcher. No lock acquisition or publication.
mod approval;
mod check;
mod follow;
mod health;
pub(in crate::watch) mod history;
mod inputs;
mod ledger;
mod runtime;
mod service;
mod transport;

pub(super) use check::{Unverified, report};
pub(crate) use inputs::parse;
pub(super) use service::{Fence, Service};
pub(crate) use transport::footer;

#[cfg(test)]
pub(super) use check::within_window;

#[cfg(test)]
pub(super) use approval::{identity, inbox_scope};
