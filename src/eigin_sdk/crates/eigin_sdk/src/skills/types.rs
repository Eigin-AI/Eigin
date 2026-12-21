/// Identifies vectors produced by the same model and preprocessing pipeline.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EmbeddingSpace {
    pub model: String,
    pub revision: String,
    pub encoding: String,
}

/// A transient vector tagged by the host that generated it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct RetrievalEmbedding {
    pub embedding_space: EmbeddingSpace,
    pub values: Vec<f64>,
}

/// One independently searchable part of the user's query.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SkillQueryPart {
    pub text: String,
    pub embedding: Option<RetrievalEmbedding>,
}

/// Searchable metadata for one eligible skill, keyed by unique ID.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SkillCandidate {
    pub id: String,
    pub name: String,
    pub descriptor: String,
    pub tool_keys: Vec<String>,
    pub embedding: Option<RetrievalEmbedding>,
}

/// A qualifying skill and its strongest evidence.
#[derive(Debug, PartialEq, uniffi::Record)]
pub struct SkillMatch {
    pub id: String,
    pub score: f64,
}

/// A completed search can have zero matches.
#[derive(Debug, PartialEq, uniffi::Enum)]
pub enum SkillRanking {
    Unavailable,
    Matches { hits: Vec<SkillMatch> },
}
