use super::{super::*, fixtures::*};

fn request_with_latency() -> RoutingRequest {
    let mut request = request();
    for model in &mut request.inventory.as_mut().unwrap().models {
        model.evidence.first_token_seconds = Some(2.);
    }
    request
}

#[test]
fn call_identity_reconsiders_once_and_preserves_first_turn_budget() {
    for conversation in [None, Some("conversation".to_owned())] {
        let router = ModelRouter::new();
        let mut request = request_with_latency();
        request.context = RoutingContext::Call;
        request.conversation_id = conversation.clone();
        request.interaction_id = Some("call-one".into());
        assert_eq!(router.resolve(request.clone(), 0., 0.).model, "a");
        assert_eq!(
            router.context_aware_hedge_delay(request.clone(), "a".into()),
            3.
        );
        request.inventory.as_mut().unwrap().models[1]
            .evidence
            .first_token_seconds = Some(0.1);
        assert_eq!(router.resolve(request.clone(), 1., 1.).model, "a");
        assert_eq!(
            router.context_aware_hedge_delay(request.clone(), "a".into()),
            3.
        );
        request.turn_id = "turn-two".into();
        assert_eq!(router.resolve(request.clone(), 2., 2.).model, "a");
        assert_eq!(
            router.context_aware_hedge_delay(request.clone(), "a".into()),
            4.
        );
        request.interaction_id = Some("call-two".into());
        request.turn_id = "turn-three".into();
        assert_eq!(router.resolve(request.clone(), 3., 3.).model, "b");
        assert_eq!(router.context_aware_hedge_delay(request, "b".into()), 3.);
    }
}

#[test]
fn concurrent_call_turns_have_exactly_one_entry_budget() {
    let router = ModelRouter::new();
    let mut first = request();
    first.context = RoutingContext::Call;
    first.interaction_id = Some("call".into());
    let mut second = first.clone();
    second.turn_id = "turn-two".into();
    std::thread::scope(|scope| {
        let first_task = scope.spawn(|| router.resolve(first.clone(), 0., 0.));
        let second_task = scope.spawn(|| router.resolve(second.clone(), 0., 0.));
        first_task.join().unwrap();
        second_task.join().unwrap();
    });
    let mut delays = [
        router.context_aware_hedge_delay(first, "a".into()),
        router.context_aware_hedge_delay(second, "a".into()),
    ];
    delays.sort_by(f64::total_cmp);
    assert_eq!(delays, [3., 4.]);
}
