//! Pinned linear classifier for canonical tool-result text.
pub(crate) mod cache;
pub(crate) mod checkpoint;
pub(crate) mod features;

pub(crate) use cache::embedded;
pub(crate) use checkpoint::Classifier;
pub(crate) use features::canonical_range;
