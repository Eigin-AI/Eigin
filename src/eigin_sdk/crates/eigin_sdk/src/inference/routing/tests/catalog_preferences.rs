use super::{super::*, fixtures::*};
use crate::inference::routing::scoring::RankingLanguage;

fn catalog_request(models: &[&str], language: RankingLanguage) -> RoutingRequest {
    let mut request = request();
    request.conversation_id = Some("new-conversation".into());
    request.language = language;
    request.current_model = models[0].into();
    let identifiers: Vec<String> = models.iter().map(|model| (*model).into()).collect();
    let inventory = request.inventory.as_mut().unwrap();
    inventory.models = routing_model_facts(identifiers.clone(), "eigin-relay://production".into());
    inventory.available = identifiers;
    inventory.enabled.clear();
    request
}

#[test]
fn stronger_corti_instant_beats_mini_with_equal_speed_evidence() {
    for language in [RankingLanguage::Danish, RankingLanguage::English] {
        let request = catalog_request(
            &["corti/corti-s1-mini-instant", "corti/corti-s1-instant"],
            language,
        );
        assert_eq!(
            ModelRouter::new().resolve(request, 0., 0.).model,
            "corti/corti-s1-instant"
        );
    }
}

#[test]
fn danish_chat_prefers_large_without_a_measured_speed_disadvantage() {
    let request = catalog_request(
        &[
            "corti/corti-s1-mini-instant",
            "corti/corti-s1-instant",
            "mistral/mistral-large-4-0",
            "mistral/mistral-medium-2604",
        ],
        RankingLanguage::Danish,
    );
    assert_eq!(
        ModelRouter::new().resolve(request, 0., 0.).model,
        "mistral/mistral-large-4-0"
    );
}

#[test]
fn assessed_nonrelay_models_use_language_and_competence() {
    for language in [RankingLanguage::Danish, RankingLanguage::English] {
        let request = catalog_request(&["claude-haiku-4-5", "claude-fable-5"], language);
        assert_eq!(
            ModelRouter::new().resolve(request, 0., 0.).model,
            "claude-fable-5"
        );
    }
}
