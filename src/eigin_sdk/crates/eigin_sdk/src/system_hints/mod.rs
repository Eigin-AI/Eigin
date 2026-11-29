//! System-hint policy and rendering from explicit host context.

mod composer;
mod configuration;
mod host;
mod rendering;
mod sections;
mod text;
mod types;

pub use composer::*;
pub use configuration::*;
pub use host::{SystemHintEffectCompletion, SystemHintHost, SystemHintReadCompletion};
pub use sections::environment::*;
pub use sections::guidance::*;
pub use sections::initiative::*;
pub use sections::intents::*;
pub use sections::interaction::*;
pub use sections::knowledge::*;
pub use sections::skills::*;
pub use sections::vocabulary::*;
pub use types::*;

use crate::knowledge::AuthorizedKnowledgeSnapshot;

#[cfg(test)]
use crate::knowledge::KnowledgeSnapshotMetadata;
use rendering::render;

#[cfg(test)]
mod tests;
