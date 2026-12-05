//! Stateful cloud and offline selection. Hosts own discovery, execution and persistence.
mod candidates;
mod diagnostics;
mod hedging;
mod identity;
mod local_health;
mod observations;
mod offline;
pub use offline::{RoutingOfflineInput, RoutingOfflineRoute};
mod policy;
mod profile;
pub use profile::*;
mod ranking;
mod reasoning;
mod remote_health;
mod router;
pub mod scoring;
pub mod scoring_observations;
mod selection;
mod speed_history;
mod state;
mod turn_selection;
mod types;

pub use candidates::routing_model_facts;
use identity::{equal, key};
pub use router::ModelRouter;
pub use types::*;

#[cfg(test)]
mod tests;
