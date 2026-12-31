//! Read-only observation of the external watcher. No lock acquisition or publication.
mod approval;
mod check;
mod follow;
mod health;
mod inputs;
mod ledger;
mod runtime;
mod service;
mod transport;

pub(super) use check::{Unverified, report};
pub(super) use service::{Fence, Service};

#[cfg(test)]
pub(super) use check::within_window;
