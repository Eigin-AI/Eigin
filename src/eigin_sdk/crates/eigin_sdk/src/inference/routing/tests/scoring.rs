use super::*;

fn score(e: &RankingEvidence, p: RankingProfile) -> RankingScore {
    score_model(e, p, RankingLanguage::Danish)
}

#[test]
fn unknown_latency_is_conservative_without_becoming_evidence() {
    for profile in [
        RankingProfile::Chat {
            complexity: ChatComplexity::Low,
        },
        RankingProfile::Chat {
            complexity: ChatComplexity::High,
        },
        RankingProfile::Call,
        RankingProfile::Watch,
    ] {
        let result = score(&RankingEvidence::default(), profile);
        let explicit_prior = score(
            &RankingEvidence {
                first_token_seconds: Some(10.),
                ..Default::default()
            },
            profile,
        );
        assert_eq!(result.total, explicit_prior.total);
        assert!(!result.has_ranking_evidence());
        assert!(result.language_suitable);
        assert!(result.contributions.iter().all(|c| c.unknown));
    }
}

#[test]
fn known_good_latency_beats_unknown_but_known_slow_latency_does_not() {
    for profile in [
        RankingProfile::Chat {
            complexity: ChatComplexity::Low,
        },
        RankingProfile::Chat {
            complexity: ChatComplexity::High,
        },
        RankingProfile::Call,
        RankingProfile::Watch,
    ] {
        let unknown = score(&RankingEvidence::default(), profile);
        let measured = |seconds| {
            score(
                &RankingEvidence {
                    first_token_seconds: Some(seconds),
                    ..Default::default()
                },
                profile,
            )
        };
        assert!(measured(4.45).total > unknown.total);
        assert!(measured(30.).total < unknown.total);
    }
}

#[test]
fn each_dimension_rewards_an_unambiguous_improvement() {
    let baseline = RankingEvidence {
        competence: Some(50.),
        language_assessments: vec![
            RankingLanguageAssessment {
                language: RankingLanguage::English,
                score: 50.,
            },
            RankingLanguageAssessment {
                language: RankingLanguage::Danish,
                score: 50.,
            },
        ],
        first_token_seconds: Some(2.),
        tokens_per_second: Some(50.),
        input_usd_per_million: Some(2.),
        output_usd_per_million: Some(2.),
    };
    let improvements = [
        RankingEvidence {
            competence: Some(75.),
            ..baseline.clone()
        },
        RankingEvidence {
            language_assessments: vec![RankingLanguageAssessment {
                language: RankingLanguage::Danish,
                score: 75.,
            }],
            ..baseline.clone()
        },
        RankingEvidence {
            first_token_seconds: Some(1.),
            ..baseline.clone()
        },
        RankingEvidence {
            tokens_per_second: Some(100.),
            ..baseline.clone()
        },
        RankingEvidence {
            input_usd_per_million: Some(1.),
            ..baseline.clone()
        },
        RankingEvidence {
            output_usd_per_million: Some(1.),
            ..baseline.clone()
        },
    ];
    for profile in [
        RankingProfile::Chat {
            complexity: ChatComplexity::Low,
        },
        RankingProfile::Chat {
            complexity: ChatComplexity::High,
        },
        RankingProfile::Call,
        RankingProfile::Watch,
    ] {
        for better in &improvements {
            assert!(score(better, profile).total > score(&baseline, profile).total);
        }
    }
}

#[test]
fn watch_trades_competence_for_latency_more_than_analytical_chat() {
    let fast = RankingEvidence {
        competence: Some(50.),
        first_token_seconds: Some(0.5),
        ..Default::default()
    };
    let capable = RankingEvidence {
        competence: Some(90.),
        first_token_seconds: Some(4.),
        ..Default::default()
    };
    assert!(
        score(&fast, RankingProfile::Watch).total > score(&capable, RankingProfile::Watch).total
    );
    assert!(
        score(
            &fast,
            RankingProfile::Chat {
                complexity: ChatComplexity::High
            }
        )
        .total
            < score(
                &capable,
                RankingProfile::Chat {
                    complexity: ChatComplexity::High
                }
            )
            .total
    );
}

#[test]
fn language_floor_does_not_treat_unknown_as_failure() {
    let evidence = RankingEvidence {
        language_assessments: vec![
            RankingLanguageAssessment {
                language: RankingLanguage::Danish,
                score: 25.,
            },
            RankingLanguageAssessment {
                language: RankingLanguage::English,
                score: 75.,
            },
        ],
        ..Default::default()
    };
    assert!(!score(&evidence, RankingProfile::Watch).language_suitable);
    assert!(
        score_model(&evidence, RankingProfile::Watch, RankingLanguage::English).language_suitable
    );
    assert!(
        score_model(&evidence, RankingProfile::Watch, RankingLanguage::Unknown).language_suitable
    );
}

#[test]
fn invalid_values_are_unknown_and_partial_prices_are_not_free() {
    let invalid = RankingEvidence {
        competence: Some(f64::NAN),
        language_assessments: vec![RankingLanguageAssessment {
            language: RankingLanguage::Danish,
            score: 101.,
        }],
        first_token_seconds: Some(-1.),
        tokens_per_second: Some(0.),
        input_usd_per_million: Some(0.),
        output_usd_per_million: None,
    };
    let result = score(
        &invalid,
        RankingProfile::Chat {
            complexity: ChatComplexity::Low,
        },
    );
    assert_eq!(
        result.total,
        score(
            &RankingEvidence::default(),
            RankingProfile::Chat {
                complexity: ChatComplexity::Low
            }
        )
        .total
    );
    assert!(result.contributions.iter().all(|c| c.unknown));
}

#[test]
fn known_free_cost_and_extreme_values_stay_finite() {
    let evidence = RankingEvidence {
        first_token_seconds: Some(f64::MAX),
        tokens_per_second: Some(f64::MAX),
        input_usd_per_million: Some(0.),
        output_usd_per_million: Some(0.),
        ..Default::default()
    };
    let result = score(&evidence, RankingProfile::Watch);
    assert!(result.total.is_finite());
    assert_eq!(result.contributions[4].score, 100.);
    assert!(!result.contributions[4].unknown);
}

#[test]
fn duplicate_or_unspecified_language_assessments_do_not_establish_suitability() {
    let evidence = RankingEvidence {
        language_assessments: vec![
            RankingLanguageAssessment {
                language: RankingLanguage::Danish,
                score: 25.,
            },
            RankingLanguageAssessment {
                language: RankingLanguage::Danish,
                score: 75.,
            },
            RankingLanguageAssessment {
                language: RankingLanguage::Unknown,
                score: 0.,
            },
            RankingLanguageAssessment {
                language: RankingLanguage::English,
                score: 75.,
            },
        ],
        ..Default::default()
    };
    for language in [RankingLanguage::Danish, RankingLanguage::Unknown] {
        let result = score_model(&evidence, RankingProfile::Watch, language);
        assert!(result.language_suitable);
        assert!(!result.has_ranking_evidence());
    }
    let english = score_model(&evidence, RankingProfile::Watch, RankingLanguage::English);
    assert!(english.has_ranking_evidence());
    assert!(english.language_suitable);
}
