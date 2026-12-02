//! Conservative speed-score updates; health exclusion remains the router's responsibility.
use super::scoring::{RankingDimension, RankingScore, latency_score, throughput_score};
use serde::Deserialize;

/// A qualified route-specific speed estimate. Values are seconds for latency and tokens/s for throughput.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankingObservation {
    pub value: f64,
    pub observed_at: f64,
    pub expires_at: f64,
    pub count: u64,
    #[serde(default)]
    pub probe: bool,
}

/// Independently qualified latency and throughput estimates for one provider/model pair.
#[derive(Default)]
pub(super) struct SpeedEstimates {
    pub latency: Option<RankingObservation>,
    pub throughput: Option<RankingObservation>,
}

/// Updates a freshly computed score once; callers supply provider/model-isolated samples.
pub fn apply_speed_observations(
    score: &mut RankingScore,
    latency: Option<RankingObservation>,
    throughput: Option<RankingObservation>,
    now: f64,
) {
    for contribution in &mut score.contributions {
        let observation = match contribution.dimension {
            RankingDimension::Latency => latency,
            RankingDimension::Throughput => throughput,
            _ => continue,
        };
        let Some(observation) = observation.filter(|sample| qualifies(sample, now)) else {
            continue;
        };
        let observed_score = match contribution.dimension {
            RankingDimension::Latency if observation.value >= 0. => {
                latency_score(observation.value)
            }
            RankingDimension::Throughput if observation.value > 0. => {
                throughput_score(observation.value)
            }
            _ => continue,
        };
        let weight = influence(&observation, now);
        contribution.observed_value = Some(observation.value);
        contribution.observation_weight = Some(weight);
        contribution.score = contribution.score * (1. - weight) + observed_score * weight;
        contribution.contribution = contribution.score * contribution.weight / 100.;
        // Preserve the unknown flag: the underlying catalog prior is still unknown.
    }
    score.total = score
        .contributions
        .iter()
        .map(|contribution| contribution.contribution)
        .sum();
}

fn influence(sample: &RankingObservation, now: f64) -> f64 {
    let freshness = (sample.expires_at - now) / (sample.expires_at - sample.observed_at);
    freshness.clamp(0., 1.) * if sample.probe { 0.5 } else { 1. }
}

/// Selects qualified evidence by current influence, then recency; exact ties retain the first input.
pub(super) fn strongest(
    first: Option<RankingObservation>,
    second: Option<RankingObservation>,
    now: f64,
) -> Option<RankingObservation> {
    let first = first.filter(|sample| qualifies(sample, now));
    let second = second.filter(|sample| qualifies(sample, now));
    match (first, second) {
        (Some(first), Some(second)) => {
            let first_weight = influence(&first, now);
            let second_weight = influence(&second, now);
            Some(
                if second_weight > first_weight
                    || (second_weight == first_weight && second.observed_at > first.observed_at)
                {
                    second
                } else {
                    first
                },
            )
        }
        (first, second) => first.or(second),
    }
}

fn qualifies(sample: &RankingObservation, now: f64) -> bool {
    sample.value.is_finite()
        && now.is_finite()
        && sample.observed_at.is_finite()
        && sample.expires_at.is_finite()
        && sample.observed_at <= now
        && sample.expires_at > now
        && (sample.expires_at - sample.observed_at).is_finite()
        && sample.count >= if sample.probe { 1 } else { 3 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inference::routing::scoring::*;

    fn baseline() -> RankingScore {
        score_model(
            &RankingEvidence::default(),
            RankingProfile::Watch,
            RankingLanguage::Danish,
        )
    }

    fn sample() -> RankingObservation {
        RankingObservation {
            value: 20.,
            observed_at: 10.,
            expires_at: 110.,
            count: 3,
            probe: false,
        }
    }

    #[test]
    fn observed_latency_uses_the_catalog_scale_and_retains_unknown_provenance() {
        let mut result = baseline();
        apply_speed_observations(
            &mut result,
            Some(RankingObservation {
                value: 6.,
                ..sample()
            }),
            None,
            10.,
        );
        let latency = result
            .contributions
            .iter()
            .find(|dimension| dimension.dimension == RankingDimension::Latency)
            .unwrap();
        assert_eq!(latency.score, 70.);
        assert!(latency.unknown);
        assert!(result.has_ranking_evidence());
    }

    #[test]
    fn observed_throughput_uses_the_catalog_scale_and_its_fifty_token_midpoint() {
        for (tokens_per_second, expected_score) in [(25., 100. / 3.), (50., 50.), (100., 200. / 3.)]
        {
            let catalog = score_model(
                &RankingEvidence {
                    tokens_per_second: Some(tokens_per_second),
                    ..Default::default()
                },
                RankingProfile::Watch,
                RankingLanguage::Danish,
            );
            let mut observed = baseline();
            apply_speed_observations(
                &mut observed,
                None,
                Some(RankingObservation {
                    value: tokens_per_second,
                    ..sample()
                }),
                10.,
            );
            for result in [&catalog, &observed] {
                let throughput = result
                    .contributions
                    .iter()
                    .find(|contribution| contribution.dimension == RankingDimension::Throughput)
                    .unwrap();
                assert!((throughput.score - expected_score).abs() < 1e-10);
            }
        }
    }

    #[test]
    fn fresh_traffic_replaces_a_slow_prior_while_a_probe_only_partly_updates_it() {
        let prior = RankingEvidence {
            first_token_seconds: Some(30.),
            ..Default::default()
        };
        let mut traffic = score_model(&prior, RankingProfile::Watch, RankingLanguage::Danish);
        let mut probe = traffic.clone();
        let observed = RankingObservation {
            value: 1.,
            ..sample()
        };
        apply_speed_observations(&mut traffic, Some(observed), None, 10.);
        apply_speed_observations(
            &mut probe,
            Some(RankingObservation {
                probe: true,
                count: 1,
                ..observed
            }),
            None,
            10.,
        );
        let latency = |score: &RankingScore| {
            score
                .contributions
                .iter()
                .find(|dimension| dimension.dimension == RankingDimension::Latency)
                .unwrap()
                .score
        };
        assert_eq!(latency(&traffic), 95.);
        assert_eq!(latency(&probe), 47.5);
    }

    #[test]
    fn evidence_selection_rejects_unqualified_samples_and_preserves_exact_ties() {
        let first = sample();
        let second = RankingObservation { value: 1., ..first };
        assert_eq!(
            strongest(Some(first), Some(second), 10.).unwrap().value,
            first.value
        );
        for invalid in [
            RankingObservation { count: 2, ..first },
            RankingObservation {
                count: 0,
                probe: true,
                ..first
            },
            RankingObservation {
                expires_at: 10.,
                ..first
            },
            RankingObservation {
                observed_at: 11.,
                ..first
            },
            RankingObservation {
                value: f64::NAN,
                ..first
            },
        ] {
            assert_eq!(
                strongest(Some(invalid), Some(second), 10.).unwrap().value,
                second.value
            );
            assert!(strongest(Some(invalid), None, 10.).is_none());
        }
    }

    #[test]
    fn slow_evidence_lowers_speed_only_and_decays() {
        let mut fresh = baseline();
        apply_speed_observations(&mut fresh, Some(sample()), None, 10.);
        let mut older = baseline();
        apply_speed_observations(&mut older, Some(sample()), None, 60.);
        assert!(fresh.total < older.total && older.total < baseline().total);
        assert_eq!(fresh.contributions[0].score, 50.);
        assert_eq!(fresh.contributions[2].score, 50.);
        assert!(fresh.language_suitable);
    }

    #[test]
    fn stale_future_sparse_and_invalid_samples_have_no_effect() {
        for observation in [
            RankingObservation {
                expires_at: 10.,
                ..sample()
            },
            RankingObservation {
                observed_at: 11.,
                ..sample()
            },
            RankingObservation {
                count: 2,
                ..sample()
            },
            RankingObservation {
                value: f64::NAN,
                ..sample()
            },
            RankingObservation {
                value: -1.,
                ..sample()
            },
        ] {
            let mut result = baseline();
            apply_speed_observations(&mut result, Some(observation), None, 10.);
            assert_eq!(result.total, baseline().total);
        }
    }

    #[test]
    fn probe_has_less_influence_than_traffic() {
        let mut probe = baseline();
        apply_speed_observations(
            &mut probe,
            Some(RankingObservation {
                count: 1,
                probe: true,
                ..sample()
            }),
            None,
            10.,
        );
        let mut traffic = baseline();
        apply_speed_observations(&mut traffic, Some(sample()), None, 10.);
        assert!(traffic.total < probe.total && probe.total < baseline().total);
    }
}
