use super::super::*;

struct Scenario {
    guidance: GuidanceContext,
    messages: Vec<HintMessage>,
}

fn context() -> Scenario {
    Scenario {
        guidance: GuidanceContext {
            bootstrap_complete: true,
            has_spaces: false,
            is_reactive: true,
            proactivity_decided: false,
            capabilities: vec![
                GuidanceCapability::CoreDocuments,
                GuidanceCapability::Knowledge,
                GuidanceCapability::Configuration,
                GuidanceCapability::Spaces,
                GuidanceCapability::Initiatives,
            ],
        },
        messages: (0..6)
            .map(|i| HintMessage {
                role: if i == 0 {
                    HintMessageRole::Assistant
                } else {
                    HintMessageRole::User
                },
                content: Some("Conversation".into()),
            })
            .collect(),
    }
}

#[test]
fn selection_respects_conditions_priorities_and_connected_domains() {
    let mut ctx = context();
    let select = |ctx: &Scenario| {
        compose_guidance(ctx, Some(&[]), 100.0, SystemHintProfile::Full)
            .unwrap()
            .map(|delivery| delivery.history_entry.id)
    };
    assert_eq!(select(&ctx).as_deref(), Some("introduce_initiative"));
    ctx.guidance.proactivity_decided = true;
    assert_eq!(select(&ctx).as_deref(), Some("collect_knowledge"));
    ctx.messages.pop();
    assert_eq!(select(&ctx).as_deref(), Some("revisit_core_docs"));
    ctx.guidance.capabilities = vec![GuidanceCapability::Spaces];
    assert_eq!(select(&ctx).as_deref(), Some("capability_spaces"));
    ctx.guidance.has_spaces = true;
    assert!(select(&ctx).is_none());
    ctx.guidance.capabilities = vec![GuidanceCapability::Configuration];
    assert_eq!(select(&ctx).as_deref(), Some("self_configure"));
    ctx.guidance.capabilities.clear();
    assert!(select(&ctx).is_none());
}

#[test]
fn custom_roles_count_toward_guidance_without_becoming_assistant_messages() {
    let mut ctx = context();
    ctx.guidance.proactivity_decided = true;
    ctx.messages[0].role = system_hint_message_role("assistant".into());
    for message in &mut ctx.messages[1..] {
        message.role = system_hint_message_role("provider:critic".into());
    }
    let delivery = compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Full)
        .unwrap()
        .unwrap();
    assert_eq!(delivery.history_entry.id, "collect_knowledge");
    ctx.messages.pop();
    let delivery = compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Full)
        .unwrap()
        .unwrap();
    assert_eq!(delivery.history_entry.id, "revisit_core_docs");
    ctx.messages[0].role = system_hint_message_role("Assistant".into());
    assert!(
        compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
}

#[test]
fn initiative_offer_requires_configuration_tools() {
    let mut ctx = context();
    ctx.guidance.capabilities = vec![GuidanceCapability::Initiatives];
    assert!(
        compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    ctx.guidance
        .capabilities
        .push(GuidanceCapability::Configuration);
    assert_eq!(
        compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Full)
            .unwrap()
            .unwrap()
            .history_entry
            .id,
        "introduce_initiative"
    );
}

#[test]
fn missing_history_bootstrap_first_exchange_and_small_profile_are_silent() {
    let mut ctx = context();
    assert!(
        compose_guidance(&ctx, None, 0.0, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    assert!(
        compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Small)
            .unwrap()
            .is_none()
    );
    ctx.guidance.bootstrap_complete = false;
    assert!(
        compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    ctx.guidance.bootstrap_complete = true;
    for message in &mut ctx.messages {
        message.role = HintMessageRole::User;
    }
    assert!(
        compose_guidance(&ctx, Some(&[]), 0.0, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
}

#[test]
fn burst_is_counted_from_latest_delivery_and_resets_at_cooldown() {
    let mut ctx = context();
    ctx.guidance.capabilities = vec![GuidanceCapability::Knowledge];
    let mut history = vec![];
    for turn in 0..4 {
        let delivery = compose_guidance(&ctx, Some(&history), turn as f64, SystemHintProfile::Full)
            .unwrap()
            .unwrap();
        assert_eq!(delivery.history_entry.show_count, turn + 1);
        assert!(!delivery.body.is_empty());
        history = vec![delivery.history_entry];
    }
    assert!(
        compose_guidance(&ctx, Some(&history), 86402.0, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    let restarted = compose_guidance(&ctx, Some(&history), 86403.0, SystemHintProfile::Full)
        .unwrap()
        .unwrap();
    assert_eq!(restarted.history_entry.show_count, 1);
    assert_eq!(restarted.history_entry.last_delivery, 86403.0);
}

fn compose_guidance(
    context: &Scenario,
    history: Option<&[GuidanceHistoryEntry]>,
    now: f64,
    profile: SystemHintProfile,
) -> Result<Option<GuidanceDelivery>, SystemHintError> {
    let history = history.map(<[GuidanceHistoryEntry]>::to_vec);
    let recorded = std::sync::Arc::new(std::sync::Mutex::new(None));
    let stored = recorded.clone();
    let effect_history = history.clone();
    let mut boundary = super::operation::Boundary::new(move |_, request| match request {
        SystemHintDataRequest::GuidanceHistory => SystemHintDataResult::GuidanceHistory {
            entries: history.clone(),
        },
        _ => panic!("Unexpected read"),
    });
    boundary.effect = Box::new(move |_, effect| match effect {
        SystemHintEffect::RecordGuidance { expected, delivery } => {
            assert_eq!(
                expected,
                effect_history
                    .as_ref()
                    .and_then(|entries| entries.iter().find(|entry| entry.id == delivery.id))
                    .cloned()
            );
            *stored.lock().unwrap() = Some(delivery);
            SystemHintEffectResult::GuidanceRecorded { accepted: true }
        }
    });
    let mut turn = super::composer::turn();
    turn.agent.guidance = Some(context.guidance.clone());
    turn.runtime.now = now;
    turn.runtime.profile = profile;
    turn.agent.skills = Some(HintSkills::default());
    turn.sources.knowledge = true;
    turn.sources.initiatives = true;
    turn.conversation.messages = context.messages.clone();
    let output = super::operation::run(
        super::operation::composer(SystemHintSection::ChatGuidance),
        turn,
        boundary,
    )?;
    let entry = recorded.lock().unwrap().take();
    assert_eq!(output.is_some(), entry.is_some());
    Ok(output.map(|body| GuidanceDelivery {
        body,
        history_entry: entry.unwrap(),
    }))
}
