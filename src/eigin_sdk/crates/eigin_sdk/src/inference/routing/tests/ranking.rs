fn resolve_new_interaction(
    router: &ModelRouter,
    mut request: RoutingRequest,
    now: f64,
    decision_time: f64,
) -> RoutingDecision {
    request.interaction_id = Some(format!("interaction-{now}"));
    request.turn_id = format!("turn-{now}");
    router.resolve(request, now, decision_time)
}

use super::super::scoring::{RankingEvidence, RankingLanguage, RankingLanguageAssessment};
use super::{super::*, fixtures::*};

fn timed_request() -> RoutingRequest {
    let mut r = request();
    for model in &mut r.inventory.as_mut().unwrap().models {
        model.evidence.first_token_seconds = Some(2.);
    }
    r
}

fn ranked_request() -> RoutingRequest {
    let mut r = request();
    r.conversation_id = Some("conversation".into());
    r.language = RankingLanguage::Danish;
    let models = &mut r.inventory.as_mut().unwrap().models;
    models[0].evidence = RankingEvidence {
        competence: Some(90.),
        language_assessments: vec![RankingLanguageAssessment {
            language: RankingLanguage::Danish,
            score: 75.,
        }],
        first_token_seconds: Some(4.),
        ..Default::default()
    };
    models[1].evidence = RankingEvidence {
        competence: Some(50.),
        language_assessments: vec![RankingLanguageAssessment {
            language: RankingLanguage::Danish,
            score: 75.,
        }],
        first_token_seconds: Some(0.5),
        ..Default::default()
    };
    r
}

#[test]
fn reconsideration_shares_selection_but_preserves_each_change_reason() {
    for (context, conversation, now, context_changed) in [
        (RoutingContext::Watch, "conversation", 1., true),
        (RoutingContext::Chat, "new-conversation", 1., false),
        (RoutingContext::Chat, "conversation", 3601., false),
    ] {
        for preferred_changes in [false, true] {
            let router = ModelRouter::new();
            let mut request = timed_request();
            request.conversation_id = Some("conversation".into());
            assert_eq!(router.resolve(request.clone(), 0., 0.).model, "a");
            if preferred_changes {
                request.inventory.as_mut().unwrap().models[1]
                    .evidence
                    .first_token_seconds = Some(0.1);
            }
            request.context = context;
            request.conversation_id = Some(conversation.into());
            let route = router.resolve(request, now, now);
            assert_eq!(route.model, if preferred_changes { "b" } else { "a" });
            let expected_change = preferred_changes.then(|| {
                if context_changed {
                    RoutingChange::ContextChanged {
                        previous: "a".into(),
                    }
                } else {
                    RoutingChange::SessionReset {
                        previous: "a".into(),
                    }
                }
            });
            assert_eq!(route.change, expected_change);
        }
    }
}

#[test]
fn context_selection_and_affinity_use_the_same_scores() {
    let router = ModelRouter::new();
    let mut r = ranked_request();
    r.message_needs_reasoning = true;
    assert_eq!(router.resolve(r.clone(), 0., 0.).model, "a");
    r.message_needs_reasoning = false;
    r.context = RoutingContext::Watch;
    let route = router.resolve(r.clone(), 1., 1.);
    assert_eq!(route.model, "b");
    assert_eq!(
        route.change,
        Some(RoutingChange::ContextChanged {
            previous: "a".into()
        })
    );
    r.inventory.as_mut().unwrap().models[0]
        .evidence
        .first_token_seconds = Some(0.);
    assert_eq!(router.resolve(r.clone(), 2., 2.).model, "b");
    r.interaction_id = Some("new-interaction".into());
    assert_eq!(router.resolve(r, 3., 3.).model, "a");
}

#[test]
fn language_floor_unknown_and_named_context_preserve_manual_selection() {
    let router = ModelRouter::new();
    let mut r = ranked_request();
    r.context = RoutingContext::Watch;
    r.inventory.as_mut().unwrap().models[0]
        .evidence
        .language_assessments[0]
        .score = 50.;
    r.inventory.as_mut().unwrap().models[1]
        .evidence
        .language_assessments = vec![RankingLanguageAssessment {
        language: RankingLanguage::Danish,
        score: 25.,
    }];
    assert_eq!(router.resolve(r.clone(), 0., 0.).model, "a");
    r.interaction_id = Some("new-interaction".into());
    r.inventory.as_mut().unwrap().models[1]
        .evidence
        .language_assessments
        .clear();
    assert_eq!(router.resolve(r.clone(), 1., 1.).model, "b");
    r.automatic = false;
    assert_eq!(router.resolve(r.clone(), 2., 2.).model, "a");
    assert!(router.hedge_candidate(r, "a".into(), 2.).is_none());
}

#[test]
fn healthy_remote_speed_can_change_initial_order_and_expiry_restores_it() {
    let router = ModelRouter::new();
    let mut r = timed_request();
    r.context = RoutingContext::Watch;
    router.replace_remote_health("provider".into(), vec![remote(vec![sample(4000., 0.)])]);
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 1., 1.).model,
        "b"
    );
    assert_eq!(resolve_new_interaction(&router, r, 100., 100.).model, "a");
}

#[test]
fn local_speed_needs_three_samples_and_is_provider_scoped() {
    let router = ModelRouter::new();
    let mut r = timed_request();
    r.context = RoutingContext::Watch;
    let mut result = outcome("a", RoutingResult::Succeeded);
    result.first_token_seconds = Some(4.);
    for time in [0., 1.] {
        router.record(result.clone(), time);
    }
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 2., 2.).model,
        "a"
    );
    router.record(result, 3.);
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 4., 4.).model,
        "b"
    );
    r.provider_id = "another-provider".into();
    r.inventory.as_mut().unwrap().provider_id = r.provider_id.clone();
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 5., 5.).model,
        "a"
    );
    r.provider_id = "provider".into();
    r.inventory.as_mut().unwrap().provider_id = r.provider_id.clone();
    assert_eq!(resolve_new_interaction(&router, r, 304., 304.).model, "a");
}

#[test]
fn local_success_supersedes_remote_speed_only_after_sufficient_samples() {
    let router = ModelRouter::new();
    let r = timed_request();
    router.replace_remote_health("provider".into(), vec![remote(vec![sample(4000., 0.)])]);
    let mut fast = outcome("a", RoutingResult::Succeeded);
    fast.first_token_seconds = Some(0.1);
    router.record(fast.clone(), 1.);
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 2., 2.).model,
        "b"
    );
    router.record(fast.clone(), 3.);
    router.record(fast, 4.);
    assert_eq!(resolve_new_interaction(&router, r, 5., 5.).model, "a");
}

#[test]
fn unknown_latency_prefers_a_known_fast_alternative_but_not_a_known_slow_one() {
    let router = ModelRouter::new();
    let mut r = request();
    r.context = RoutingContext::Watch;
    r.inventory.as_mut().unwrap().models[1]
        .evidence
        .first_token_seconds = Some(4.45);
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 0., 0.).model,
        "b"
    );
    r.inventory.as_mut().unwrap().models[1]
        .evidence
        .first_token_seconds = Some(30.);
    assert_eq!(resolve_new_interaction(&router, r, 1., 1.).model, "a");
}

#[test]
fn prices_alone_keep_legacy_order_until_quality_evidence_exists() {
    let router = ModelRouter::new();
    let mut r = request();
    let m = &mut r.inventory.as_mut().unwrap().models;
    m[0].evidence.input_usd_per_million = Some(10.);
    m[0].evidence.output_usd_per_million = Some(10.);
    m[1].evidence.input_usd_per_million = Some(0.1);
    m[1].evidence.output_usd_per_million = Some(0.1);
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 0., 0.).model,
        "a"
    );
    for model in &mut r.inventory.as_mut().unwrap().models {
        model.evidence.competence = Some(75.);
    }
    assert_eq!(resolve_new_interaction(&router, r, 1., 1.).model, "b");
}

#[test]
fn failed_and_cancelled_outcomes_do_not_supply_speed_evidence() {
    let router = ModelRouter::new();
    let r = request();
    for result in [
        RoutingResult::Cancelled,
        failed(RoutingFailure::NotTheModelsFault),
    ] {
        for time in [0., 1., 2.] {
            let mut o = outcome("a", result.clone());
            o.first_token_seconds = Some(5.);
            router.record(o, time);
        }
    }
    assert_eq!(resolve_new_interaction(&router, r, 3., 3.).model, "a");
}

#[test]
fn newer_remote_speed_beats_local_and_equal_time_prefers_local() {
    let router = ModelRouter::new();
    let r = timed_request();
    let mut fast = outcome("a", RoutingResult::Succeeded);
    fast.first_token_seconds = Some(0.1);
    for time in [0., 1., 2.] {
        router.record(fast.clone(), time);
    }
    router.replace_remote_health(
        "provider".into(),
        vec![remote(vec![RoutingHealthSample {
            expires_at: 300.,
            ..sample(5000., 2.)
        }])],
    );
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 3., 3.).model,
        "a"
    );
    router.replace_remote_health(
        "provider".into(),
        vec![remote(vec![RoutingHealthSample {
            expires_at: 302.,
            ..sample(5000., 4.)
        }])],
    );
    assert_eq!(resolve_new_interaction(&router, r, 5., 5.).model, "b");
}

#[test]
fn fresh_speed_evidence_keeps_a_healthy_conversation_anchor() {
    let router = ModelRouter::new();
    let mut r = timed_request();
    r.conversation_id = Some("ongoing".into());
    assert_eq!(router.resolve(r.clone(), 0., 0.).model, "a");
    router.replace_remote_health("provider".into(), vec![remote(vec![sample(5000., 1.)])]);
    assert_eq!(router.resolve(r.clone(), 2., 2.).model, "a");
    r.conversation_id = Some("fresh".into());
    assert_eq!(router.resolve(r, 3., 3.).model, "b");
}

#[test]
fn language_fallback_preserves_capabilities_and_health() {
    let router = ModelRouter::new();
    let mut r = ranked_request();
    r.interaction_id = Some("new-interaction".into());
    for m in &mut r.inventory.as_mut().unwrap().models {
        m.evidence.language_assessments = vec![RankingLanguageAssessment {
            language: RankingLanguage::Danish,
            score: 25.,
        }];
    }
    r.inventory.as_mut().unwrap().models[0].supports_tools = false;
    assert_eq!(router.resolve(r.clone(), 0., 0.).model, "b");
    r.inventory.as_mut().unwrap().models[0].supports_tools = true;
    router.record(outcome("b", failed(RoutingFailure::ProviderOverloaded)), 1.);
    assert_eq!(router.resolve(r, 2., 2.).model, "a");
}

#[test]
fn missing_metrics_do_not_evict_samples_and_new_samples_replace_old_ones() {
    let router = ModelRouter::new();
    let r = timed_request();
    let mut measured = outcome("a", RoutingResult::Succeeded);
    measured.first_token_seconds = Some(4.);
    for time in [0., 1., 2., 3.] {
        router.record(measured.clone(), time);
    }
    for time in [4., 5., 6., 7.] {
        router.record(outcome("a", RoutingResult::Succeeded), time);
    }
    assert_eq!(
        resolve_new_interaction(&router, r.clone(), 8., 8.).model,
        "b"
    );
    measured.first_token_seconds = Some(0.1);
    for time in [9., 10., 11.] {
        router.record(measured.clone(), time);
    }
    assert_eq!(resolve_new_interaction(&router, r, 12., 12.).model, "a");
}

#[test]
fn context_hedge_budgets_preserve_health_shortening() {
    let router = ModelRouter::new();
    let mut r = request();
    assert_eq!(router.context_aware_hedge_delay(r.clone(), "a".into()), 6.);
    r.context = RoutingContext::Call;
    assert_eq!(router.context_aware_hedge_delay(r.clone(), "a".into()), 3.);
    router.resolve(r.clone(), 0., 0.);
    assert_eq!(router.context_aware_hedge_delay(r.clone(), "a".into()), 3.);
    r.turn_id = "turn-2".into();
    assert_eq!(router.context_aware_hedge_delay(r.clone(), "a".into()), 4.);
    r.interaction_id = Some("new-interaction".into());
    assert_eq!(router.context_aware_hedge_delay(r.clone(), "a".into()), 3.);
    r.context = RoutingContext::Watch;
    r.interaction_id = None;
    assert_eq!(router.context_aware_hedge_delay(r, "a".into()), 3.);
    let mut slow = outcome("a", RoutingResult::Succeeded);
    slow.first_token_seconds = Some(11.);
    for time in [0., 1.] {
        router.record(slow.clone(), time);
    }
    assert_eq!(router.context_aware_hedge_delay(request(), "a".into()), 3.);
}

#[test]
fn a_newer_probe_does_not_displace_stronger_remote_traffic() {
    let router = ModelRouter::new();
    let request = timed_request();
    let traffic = sample(100., 10.);
    let probe = RoutingHealthSample {
        count: 1,
        probe: true,
        ..sample(5000., 11.)
    };
    router.replace_remote_health("provider".into(), vec![remote(vec![traffic, probe])]);
    assert_eq!(
        resolve_new_interaction(&router, request.clone(), 11., 11.).model,
        "a"
    );
    let renewed_probe = RoutingHealthSample {
        count: 1,
        probe: true,
        expires_at: 180.,
        ..sample(5000., 80.)
    };
    router.replace_remote_health(
        "provider".into(),
        vec![remote(vec![sample(100., 10.), renewed_probe])],
    );
    assert_eq!(
        resolve_new_interaction(&router, request, 80., 80.).model,
        "b"
    );
}
