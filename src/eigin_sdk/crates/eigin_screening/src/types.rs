use std::{fmt, ops::Range};

/// Detection result for the assessed part. Carries no authorization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Flagged,
    NotFlagged,
    Inconclusive,
}

/// Reason a part was left unassessed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    PolicySkip,
    InputLimit,
    InvalidFormat,
    Unreadable,
    UnsupportedInput,
    Unimplemented,
}

/// A qualifying finding. No span means the finding applies to the whole part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub reason: String,
    /// Nonempty, half-open byte offsets into the original UTF-8 text.
    pub span: Option<Range<usize>>,
}

/// Progress and findings for one configured check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckState {
    Completed(Vec<Finding>),
    Interrupted {
        reason: String,
        findings: Vec<Finding>,
    },
    NotRun {
        reason: String,
    },
}

impl CheckState {
    pub(crate) fn findings(&self) -> &[Finding] {
        match self {
            Self::Completed(findings) | Self::Interrupted { findings, .. } => findings,
            Self::NotRun { .. } => &[],
        }
    }
}

/// Coverage entry identified by the configured check's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
}

/// Evidence for the result, including checks left unrun.
#[derive(Debug, PartialEq, Eq)]
pub enum Coverage {
    Unassessed(StopReason),
    Checks(Vec<Check>),
}

/// A finding did not refer to a nonempty slice of the original text.
#[derive(Debug, PartialEq, Eq)]
pub struct InvalidSpan;
impl fmt::Display for InvalidSpan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid original-text byte span")
    }
}
impl std::error::Error for InvalidSpan {}
