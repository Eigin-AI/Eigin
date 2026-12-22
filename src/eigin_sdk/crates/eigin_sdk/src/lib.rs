//! Portable entry point for the Eigin SDK.

#[cfg(target_arch = "wasm32")]
extern crate uniffi_runtime_wasm as _;

uniffi::setup_scaffolding!();

/// Transient streamed replies and tool-result transcripts.
pub mod agent;
/// Context estimation, selection, and summary parsing.
pub mod context;
/// Conversation preparation and message display.
pub mod conversation;
mod diagnostics;
/// Shared platform capabilities for provider sessions.
pub mod host;
pub(crate) use host::clock;
/// Platform HTTP byte transport and cancellation.
pub use host::http;
/// Portable inference provider operations.
pub mod inference;
/// Experimental source-backed knowledge workspaces.
pub mod knowledge;
/// Curated model knowledge and preference policy.
pub mod model_catalog;
/// Relay API client operations.
pub mod relay;
/// Experimental skill retrieval over host-supplied candidates.
pub mod skills;
/// Experimental system-hint configuration, policy, and rendering.
pub mod system_hints;
/// Markdown conversion, truncation and speech preparation.
pub mod text;

pub use diagnostics::*;

/// License and copyright notices for SDK runtime dependencies across supported hosts.
pub const THIRD_PARTY_NOTICES: &str = include_str!("../../../THIRD-PARTY-NOTICES.txt");

/// A failure while preparing the SDK for use.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum InitializationError {
    /// A required SDK capability is unavailable.
    #[error("SDK initialization unavailable: {reason}")]
    Unavailable { reason: String },
}

/// Initializes the SDK without storage, network access, or platform services.
///
/// Repeated calls are safe. Initialization currently needs no shared state.
#[uniffi::export]
pub async fn initialize() -> Result<(), InitializationError> {
    Ok(())
}

#[cfg(feature = "binding-tests")]
mod binding_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn initializes_repeatedly_without_host_services() {
        futures::executor::block_on(async {
            super::initialize().await.unwrap();
            super::initialize().await.unwrap();
        });
    }
}

/// Embedded and host-supplied prompt catalogs.
pub mod prompts;

/// OAuth authorization-code flow and reusable PKCE steps.
pub mod oauth;

/// Host declarations and prepared parts for tool-result screening.
pub mod screening;
