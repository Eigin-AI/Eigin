//! Display projections over an assistant message snapshot.

mod attribution;
mod fence;
mod lines;
mod splitter;
mod types;

pub use fence::conversation_attribution_markers;
pub use splitter::conversation_split_content_blocks;
pub use types::*;

#[cfg(test)]
mod tests;
