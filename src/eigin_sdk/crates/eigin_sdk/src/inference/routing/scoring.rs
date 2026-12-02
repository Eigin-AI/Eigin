//! Context-weighted ranking inputs and explanations. Eligibility and affinity stay separate.

use serde::{Deserialize, Serialize};

const UNKNOWN_LATENCY_SECONDS: f64 = 10.;
const THROUGHPUT_MIDPOINT_TOKENS_PER_SECOND: f64 = 50.;

/// Task complexity within a chat interaction.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatComplexity {
    #[default]
    Low,
    High,
}

/// Interaction preferences independent of model capabilities and reasoning controls.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(tag = "context", rename_all = "snake_case")]
pub enum RankingProfile {
    Chat { complexity: ChatComplexity },
    Call,
    Watch,
}

impl Default for RankingProfile {
    fn default() -> Self {
        Self::Chat {
            complexity: ChatComplexity::Low,
        }
    }
}

/// Intended response language; unsupported or unspecified languages use a neutral prior.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize, uniffi::Enum,
)]
#[serde(rename_all = "snake_case")]
pub enum RankingLanguage {
    English,
    Danish,
    #[default]
    Unknown,
}

/// A model's assessed proficiency in one supported response language.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct RankingLanguageAssessment {
    pub language: RankingLanguage,
    pub score: f64,
}

/// Raw catalog expectations. Unknown latency assumes ten seconds; other unknowns use neutral scores.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, uniffi::Record)]
#[serde(default, deny_unknown_fields)]
pub struct RankingEvidence {
    pub competence: Option<f64>,
    pub language_assessments: Vec<RankingLanguageAssessment>,
    pub first_token_seconds: Option<f64>,
    pub tokens_per_second: Option<f64>,
    pub input_usd_per_million: Option<f64>,
    pub output_usd_per_million: Option<f64>,
}

impl RankingEvidence {
    /// Returns a valid, unambiguous assessment; absent or conflicting evidence stays unknown.
    pub fn language_score(&self, language: RankingLanguage) -> Option<f64> {
        if language == RankingLanguage::Unknown {
            return None;
        }
        let mut assessments = self
            .language_assessments
            .iter()
            .filter(|assessment| assessment.language == language);
        let score = assessments.next()?.score;
        if assessments.next().is_some() {
            return None;
        }
        valid_score(score).then_some(score)
    }
}

/// A dimension of model preference, independent of routing eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RankingDimension {
    Competence,
    Latency,
    Throughput,
    Language,
    Cost,
}

/// Named percentage weights for each dimension of a ranking profile.
struct RankingWeights {
    competence: f64,
    latency: f64,
    throughput: f64,
    language: f64,
    cost: f64,
}

impl RankingWeights {
    fn for_dimension(&self, dimension: RankingDimension) -> f64 {
        match dimension {
            RankingDimension::Competence => self.competence,
            RankingDimension::Latency => self.latency,
            RankingDimension::Throughput => self.throughput,
            RankingDimension::Language => self.language,
            RankingDimension::Cost => self.cost,
        }
    }
}

/// A dimension's score and the weighted points it adds to the total ranking score.
#[derive(Clone, Debug, Serialize)]
pub struct RankingContribution {
    pub dimension: RankingDimension,
    pub score: f64,
    pub weight: f64,
    /// Points added to the total: score × percentage weight / 100.
    pub contribution: f64,
    pub unknown: bool,
    pub observed_value: Option<f64>,
    pub observation_weight: Option<f64>,
}

/// An explainable preference score, separate from capability and health eligibility.
#[derive(Clone, Debug, Serialize)]
pub struct RankingScore {
    pub total: f64,
    pub language_suitable: bool,
    pub contributions: Vec<RankingContribution>,
}

impl RankingScore {
    /// Whether quality or performance evidence can justify replacing legacy preference order.
    pub fn has_ranking_evidence(&self) -> bool {
        self.contributions.iter().any(|contribution| {
            contribution.dimension != RankingDimension::Cost
                && (!contribution.unknown || contribution.observation_weight.is_some())
        })
    }
}

impl RankingProfile {
    fn weights(self) -> RankingWeights {
        match self {
            Self::Chat {
                complexity: ChatComplexity::Low,
            } => RankingWeights {
                competence: 15.,
                latency: 50.,
                throughput: 5.,
                language: 25.,
                cost: 5.,
            },
            Self::Chat {
                complexity: ChatComplexity::High,
            } => RankingWeights {
                competence: 45.,
                latency: 10.,
                throughput: 10.,
                language: 25.,
                cost: 10.,
            },
            Self::Call => RankingWeights {
                competence: 20.,
                latency: 35.,
                throughput: 10.,
                language: 30.,
                cost: 5.,
            },
            Self::Watch => RankingWeights {
                competence: 10.,
                latency: 45.,
                throughput: 10.,
                language: 30.,
                cost: 5.,
            },
        }
    }
}

/// Converts valid seconds to latency credit; waits of twenty seconds exhaust it.
pub(super) fn latency_score(seconds: f64) -> f64 {
    100. - 5. * seconds.clamp(0., 20.)
}

/// Maps positive throughput to credit: 50 tokens/s earns 50 points, with diminishing returns toward 100.
pub(super) fn throughput_score(tokens_per_second: f64) -> f64 {
    100. / (1. + THROUGHPUT_MIDPOINT_TOKENS_PER_SECOND / tokens_per_second)
}

/// Whether an assessed quality score is finite and within the shared 0–100 scale.
pub(crate) fn valid_score(score: f64) -> bool {
    score.is_finite() && (0.0..=100.0).contains(&score)
}

fn valid(value: Option<f64>, minimum: f64, maximum: f64) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= minimum && *value <= maximum)
}

/// Scores model expectations using fixed scales; adding candidates cannot change this result.
pub fn score_model(
    evidence: &RankingEvidence,
    profile: RankingProfile,
    language: RankingLanguage,
) -> RankingScore {
    let language = evidence.language_score(language);
    let latency = valid(evidence.first_token_seconds, 0., f64::MAX).map(latency_score);
    let throughput =
        valid(evidence.tokens_per_second, f64::MIN_POSITIVE, f64::MAX).map(throughput_score);
    let cost = valid(evidence.input_usd_per_million, 0., f64::MAX)
        .zip(valid(evidence.output_usd_per_million, 0., f64::MAX))
        .map(|(input, output)| 100. / (1. + (0.8 * input + 0.2 * output) / 2.));
    let dimensions = [
        (
            RankingDimension::Competence,
            evidence.competence.filter(|score| valid_score(*score)),
        ),
        (RankingDimension::Latency, latency),
        (RankingDimension::Throughput, throughput),
        (RankingDimension::Language, language),
        (RankingDimension::Cost, cost),
    ];
    let weights = profile.weights();
    let contributions: Vec<_> = dimensions
        .into_iter()
        .map(|(dimension, value)| {
            let weight = weights.for_dimension(dimension);
            let prior = if dimension == RankingDimension::Latency {
                latency_score(UNKNOWN_LATENCY_SECONDS)
            } else {
                50.
            };
            let score = value.unwrap_or(prior);
            RankingContribution {
                dimension,
                score,
                weight,
                contribution: score * weight / 100.,
                unknown: value.is_none(),
                observed_value: None,
                observation_weight: None,
            }
        })
        .collect();
    RankingScore {
        total: contributions
            .iter()
            .map(|contribution| contribution.contribution)
            .sum(),
        language_suitable: language.is_none_or(|value| value >= 50.),
        contributions,
    }
}

#[cfg(test)]
#[path = "tests/scoring.rs"]
mod tests;
