use super::{super::*, fixtures::*};
use crate::inference::routing::scoring::{
    RankingEvidence, RankingLanguage, RankingLanguageAssessment,
};

fn evidence(competence: f64, danish: f64, latency: Option<f64>) -> RankingEvidence {
    RankingEvidence {
        competence: Some(competence),
        language_assessments: vec![RankingLanguageAssessment {
            language: RankingLanguage::Danish,
            score: danish,
        }],
        first_token_seconds: latency,
        ..Default::default()
    }
}

fn preference(
    context: RoutingContext,
    complex: bool,
    first: RankingEvidence,
    second: RankingEvidence,
) -> String {
    let mut request = request();
    request.conversation_id = Some("calibration".into());
    request.context = context;
    request.message_needs_reasoning = complex;
    request.language = RankingLanguage::Danish;
    let models = &mut request.inventory.as_mut().unwrap().models;
    for model in models.iter_mut() {
        model.supports_reasoning = complex;
        model.reasoning_control = None;
    }
    models[0].evidence = first;
    models[1].evidence = second;
    ModelRouter::new().resolve(request, 0., 0.).model
}

#[test]
fn watch_prefers_better_language_for_moderate_delays_but_not_severe_slowdowns() {
    assert_eq!(
        preference(
            RoutingContext::Watch,
            false,
            evidence(80., 75., Some(3.)),
            evidence(80., 50., Some(1.))
        ),
        "a"
    );
    assert_eq!(
        preference(
            RoutingContext::Watch,
            false,
            evidence(90., 75., Some(8.)),
            evidence(75., 50., Some(1.5))
        ),
        "b"
    );
}

#[test]
fn language_ineligibility_cannot_be_offset_by_competence_and_speed() {
    assert_eq!(
        preference(
            RoutingContext::Call,
            false,
            evidence(65., 75., Some(3.)),
            evidence(100., 25., Some(0.1))
        ),
        "a"
    );
}

#[test]
fn call_tolerates_moderate_latency_for_quality_but_simple_chat_prefers_speed() {
    let mut capable = evidence(90., 75., Some(4.));
    capable.input_usd_per_million = Some(0.7);
    capable.output_usd_per_million = Some(2.1);
    let mut faster = evidence(65., 75., Some(1.));
    faster.input_usd_per_million = Some(1.5);
    faster.output_usd_per_million = Some(7.5);
    assert_eq!(
        preference(RoutingContext::Call, false, capable.clone(), faster.clone()),
        "a"
    );
    assert_eq!(
        preference(RoutingContext::Chat, false, capable.clone(), faster.clone()),
        "b"
    );
    capable.first_token_seconds = Some(8.);
    assert_eq!(
        preference(RoutingContext::Call, false, capable.clone(), faster.clone()),
        "b"
    );
    assert_eq!(preference(RoutingContext::Chat, true, capable, faster), "a");
}

#[test]
fn unknown_latency_loses_to_known_good_but_beats_severe_delay_with_better_language() {
    assert_eq!(
        preference(
            RoutingContext::Watch,
            false,
            evidence(80., 50., None),
            evidence(80., 50., Some(4.))
        ),
        "b"
    );
    assert_eq!(
        preference(
            RoutingContext::Chat,
            false,
            evidence(80., 75., Some(30.)),
            evidence(80., 50., None)
        ),
        "b"
    );
}

#[test]
fn production_catalog_language_evidence_excludes_flash_even_when_it_is_fast() {
    let mut request = request();
    request.conversation_id = Some("calibration".into());
    request.context = RoutingContext::Watch;
    request.language = RankingLanguage::Danish;
    let identifiers = vec!["z-ai/glm-5.3-flash".to_owned(), "z-ai/glm-5.3".to_owned()];
    request.current_model = identifiers[0].clone();
    let inventory = request.inventory.as_mut().unwrap();
    inventory.models =
        routing_model_facts(identifiers.clone(), "https://openrouter.ai/api/v1".into());
    inventory.available = identifiers;
    inventory.enabled.clear();
    inventory.models[0].evidence.first_token_seconds = Some(0.1);
    assert_eq!(
        ModelRouter::new().resolve(request, 0., 0.).model,
        "z-ai/glm-5.3"
    );
}
