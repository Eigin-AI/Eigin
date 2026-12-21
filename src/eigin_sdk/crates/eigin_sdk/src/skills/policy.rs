/// Relevance floors and result caps for automatic hints and explicit searches.
#[derive(uniffi::Record)]
pub struct SkillRankingDefaults {
    pub hint_threshold: f64,
    pub hint_limit: u64,
    pub search_threshold: f64,
    pub search_limit: u64,
}

/// Hints favor precision. Explicit search allows the agent to evaluate weaker matches.
#[uniffi::export]
pub fn skill_ranking_defaults() -> SkillRankingDefaults {
    SkillRankingDefaults {
        hint_threshold: 0.55,
        hint_limit: 4,
        search_threshold: 0.3,
        search_limit: 5,
    }
}
