/// Host-declared origin, independent of check results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Unknown,
    /// Text written by the host.
    System,
    External,
    /// Text the host can attribute directly to the user.
    User,
}

/// Build the source reference for a host-declared relay operation.
pub fn relay_source(operation: &str) -> String {
    format!("relay:{operation}")
}

/// Where a part came from. A combined excerpt can reference multiple source documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provenance {
    pub origin: Origin,
    /// Opaque host references, such as document IDs or URLs. May be empty.
    pub sources: Vec<String>,
}

/// Identifies an assessed part and preserves its origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub revision_id: String,
    pub part_id: String,
    pub provenance: Provenance,
}

/// Original text or a marker for input that cannot be screened as text.
#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    Text(&'a str),
    /// The original envelope could not be split reliably.
    Fallback(&'a str),
    /// JSON text declared by the tool owner, with its original spelling.
    Json(&'a str),
    Unsupported,
}

/// One separately assessable part of a candidate.
#[derive(Debug)]
pub struct Part<'a> {
    /// Host ID unique within this revision.
    pub part_id: String,
    pub provenance: Provenance,
    pub input: Input<'a>,
}

impl Part<'_> {
    pub(crate) fn into_identity(self, revision_id: &str) -> Identity {
        Identity {
            revision_id: revision_id.into(),
            part_id: self.part_id,
            provenance: self.provenance,
        }
    }
}

/// One immutable revision of a host result, such as a tool response.
#[derive(Debug)]
pub struct Candidate<'a> {
    /// The host assigns a new ID when the result changes.
    pub revision_id: String,
    pub parts: Vec<Part<'a>>,
}
