//! Deterministic system markers and bilingual command patterns.
mod checks;
mod matcher;

pub(crate) use checks::{CHECKS, Rule};
pub(crate) use matcher::{Cue, cues, find, tag};
