//! Show duty state alongside verified worker activity and operator decisions.
mod details;
mod labels;
mod overview;

pub(super) use details::{details, open};
pub(super) use overview::list;
