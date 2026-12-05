use super::*;
use crate::inference::eigin_relay::relay_profile_families;

const ALLOWED: &str = "mistral/mistral-medium-2604";
const EXCLUDED: &str = "claude-sonnet-5";

fn profiled_request() -> RoutingRequest {
    let mut input = route();
    input.current_model = EXCLUDED.into();
    input.automatic = false;
    input.requirements.model_families = Some(relay_profile_families("european".into()));
    let inventory = input.inventory.as_mut().unwrap();
    inventory.available = vec![EXCLUDED.into(), ALLOWED.into()];
    inventory.enabled = inventory.available.clone();
    inventory.models = vec![model(EXCLUDED, 0), model(ALLOWED, 1)];
    input
}

#[test]
fn a_profile_on_an_arbitrary_provider_replaces_an_excluded_pin_before_dispatch() {
    let _diagnostics = diagnostics_lock();
    block_on(async {
        let (_, platform, effects) = setup(profiled_request());
        platform
            .execution
            .streams
            .lock()
            .unwrap()
            .insert(ALLOWED.into(), Stream::new(vec![text("answer"), finish()]));
        let mut request = effects.start(EXCLUDED.into()).await.unwrap();
        assert_eq!(request.next().await.unwrap(), Some(text("answer")));
        assert_eq!(*platform.execution.opens.lock().unwrap(), [ALLOWED]);
    });
}

#[test]
fn refreshed_empty_offer_revokes_even_a_previously_prepared_candidate() {
    let _diagnostics = diagnostics_lock();
    block_on(async {
        let input = profiled_request();
        let mut inventory = input.inventory.clone().unwrap();
        let (_, platform, effects) = setup(input);
        assert!(effects.prepare(1, ALLOWED.into()).await.is_ok());
        inventory.enabled.clear();
        *platform.inventory.lock().unwrap() = Some(inventory);
        effects.refresh_catalog().await;
        assert!(matches!(
            effects.open(1, ALLOWED.into(), None).await,
            Err(RequestError::NoEligibleModel)
        ));
        assert!(
            effects
                .rank_replacement(ALLOWED.into(), classified(RoutingFailure::ModelNotFound))
                .await
                .is_none()
        );
        assert!(platform.execution.opens.lock().unwrap().is_empty());
    });
}

#[test]
fn preflight_keeps_an_eligible_model_and_requires_an_offer_for_a_profile() {
    let router = ModelRouter::with_catalog();
    let mut request = profiled_request();
    assert_eq!(
        router
            .starting_model(Some(request.clone()), ALLOWED.into(), 0.0)
            .as_deref(),
        Some(ALLOWED)
    );
    request.inventory = None;
    assert_eq!(
        router.starting_model(Some(request), ALLOWED.into(), 0.0),
        None
    );
    assert_eq!(
        router.starting_model(None, EXCLUDED.into(), 0.0).as_deref(),
        Some(EXCLUDED)
    );
}
