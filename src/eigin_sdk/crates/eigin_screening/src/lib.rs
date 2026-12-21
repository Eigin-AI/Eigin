//! Local, per-part screening evidence. Hosts decide how to act on a report.
//!
//! ```
//! use eigin_screening::{screen, Candidate, Input, Origin, Outcome, Part, Provenance};
//!
//! let candidate = Candidate {
//!     revision_id: "response-7:v1".into(),
//!     parts: vec![Part {
//!         part_id: "body".into(),
//!         provenance: Provenance { origin: Origin::External, sources: vec!["search:1".into()] },
//!         input: Input::Text("Today's weather"),
//!     }],
//! };
//! assert_eq!(screen(candidate)[0].outcome(), Outcome::NotFlagged);
//! ```

mod assessment;
mod budget;
mod canonical;
mod classifier;

mod part;
mod rules;
mod screen;
/// Offline model development and paired evaluation.
#[cfg(any(test, feature = "tooling"))]
pub mod tooling;
mod types;

pub use assessment::Assessment;
pub use budget::Budget;
pub use canonical::MAX_PART_BYTES;
pub use part::{Candidate, Identity, Input, Origin, Part, Provenance, relay_source};
pub use screen::{policy_skip, screen, screen_part};
pub use types::{Check, CheckState, Coverage, Finding, InvalidSpan, Outcome, StopReason};

/// Prepare completed tool output using the dispatched host tool's declaration.
pub mod tool_result;
