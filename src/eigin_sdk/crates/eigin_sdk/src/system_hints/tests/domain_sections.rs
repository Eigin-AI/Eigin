use super::super::*;

#[test]
fn intent_cues_preserve_schedule_order_event_distance_and_next_pending_action() {
    let intent = HintIntent {
        content: "Learn Rust. Then Swift.".into(),
        tasks: vec![
            HintIntentTask {
                content: "done".into(),
                completed: true,
            },
            HintIntentTask {
                content: "  Read\n the book ".into(),
                completed: false,
            },
        ],
        events: vec![
            HintIntentEvent {
                at: 99.0,
                calendar_days_from_now: 0,
            },
            HintIntentEvent {
                at: 120.0,
                calendar_days_from_now: 3,
            },
        ],
        schedules: vec![
            HintIntentSchedule {
                next_local_day_offset: Some(1),
                previous_local_day_offset: Some(0),
            },
            HintIntentSchedule {
                next_local_day_offset: Some(0),
                previous_local_day_offset: None,
            },
        ],
    };
    let output = compose_intents(
        std::slice::from_ref(&intent),
        100.0,
        SystemHintProfile::Full,
    )
    .unwrap()
    .unwrap();
    assert!(output.starts_with(
        "- Learn Rust. (scheduled tomorrow, in 3 days, 1 open task). Next: Read the book\n"
    ));
    assert!(output.contains("list_intents"));
    let compact = compose_intents(&vec![intent; 5], 100.0, SystemHintProfile::Small)
        .unwrap()
        .unwrap();
    assert_eq!(compact.lines().count(), 3);
    assert!(!compact.contains("list_intents"));
}

#[test]
fn intent_summary_preserves_graphemes_and_clause_fallback() {
    let make = |content| HintIntent {
        content,
        tasks: vec![],
        events: vec![],
        schedules: vec![],
    };
    let output = compose_intents(
        &[make(format!("Brief clause — {}", "long ".repeat(30)))],
        0.0,
        SystemHintProfile::Small,
    )
    .unwrap()
    .unwrap();
    assert_eq!(output, "- Brief clause");
    let output = compose_intents(&[make("👩🏽‍💻".repeat(91))], 0.0, SystemHintProfile::Small)
        .unwrap()
        .unwrap();
    assert_eq!(output, format!("- {}…", "👩🏽‍💻".repeat(90)));
}

const INTENT: &str = "11111111-1111-1111-1111-111111111111";

pub(super) fn initiative() -> HintInitiative {
    let occurrence = HintInitiativeOccurrence {
        id: "current".into(),
        chat_id: "current-chat".into(),
        agent_id: "agent".into(),
        space_id: None,
        started_at: Some(100.0),
        completed: false,
        intent_ids: vec![INTENT.into()],
        output_message_ids: vec![],
        messages: vec![],
    };
    HintInitiative {
        occurrence,
        delivery_agent_id: "agent".into(),
        delivery_space_id: None,
        delivery_valid: true,
        tasks: vec![HintInitiativeTask {
            intent_id: INTENT.into(),
            instructions: "Check the weather.".into(),
        }],
        history: vec![],
        preparations: None,
    }
}

#[test]
fn initiative_scope_stale_and_historical_policy_are_distinct() {
    let mut data = initiative();
    assert!(
        compose_initiative(
            &data,
            "other",
            &None,
            Some("current-chat"),
            false,
            100.0,
            SystemHintProfile::Full
        )
        .unwrap()
        .is_none()
    );
    assert!(
        compose_initiative(
            &data,
            "agent",
            &Some("private".into()),
            Some("current-chat"),
            false,
            100.0,
            SystemHintProfile::Full
        )
        .unwrap()
        .is_none()
    );
    assert!(
        compose_initiative(
            &data,
            "agent",
            &None,
            Some("wrong-chat"),
            false,
            100.0,
            SystemHintProfile::Full
        )
        .unwrap()
        .is_none()
    );
    let current = compose_initiative(
        &data,
        "agent",
        &None,
        Some("current-chat"),
        false,
        100.0,
        SystemHintProfile::Full,
    )
    .unwrap()
    .unwrap();
    assert!(current.contains("Check the weather."));
    data.delivery_valid = false;
    let stale = compose_initiative(
        &data,
        "agent",
        &None,
        Some("current-chat"),
        false,
        100.0,
        SystemHintProfile::Full,
    )
    .unwrap()
    .unwrap();
    assert!(!stale.contains("Check the weather."));
    let historical = compose_initiative(
        &data,
        "agent",
        &None,
        Some("current-chat"),
        true,
        100.0,
        SystemHintProfile::Full,
    )
    .unwrap()
    .unwrap();
    assert!(historical.contains("Check the weather."));
    assert_ne!(current, historical);
}

#[test]
fn initiative_filters_and_caps_findings_and_history_without_escaping() {
    let mut data = initiative();
    data.preparations = Some(super::preparations::snapshot(
        HintScope {
            agent_id: "agent".into(),
            space_id: None,
        }
        .key(),
        INTENT,
        (0..7)
            .map(|i| {
                (
                    format!("finding_{i}"),
                    i,
                    "source".repeat(200),
                    format!("<raw-{i}>"),
                )
            })
            .collect(),
    ));
    let mut previous = data.occurrence.clone();
    previous.id = "previous".into();
    previous.chat_id = "previous-chat".into();
    previous.started_at = Some(50.0);
    previous.output_message_ids = vec!["message".into()];
    previous.messages = vec![HintInitiativeOutput {
        id: "message".into(),
        role: HintMessageRole::Assistant,
        content: "history".repeat(1500),
        at: 51.0,
        is_compaction_summary: false,
    }];
    data.history.push(previous.clone());
    previous.id = "private".into();
    previous.chat_id = "private-chat".into();
    previous.space_id = Some("private".into());
    data.history.push(previous);
    let small = compose_initiative(
        &data,
        "agent",
        &None,
        Some("current-chat"),
        false,
        100.0,
        SystemHintProfile::Small,
    )
    .unwrap()
    .unwrap();
    assert!(small.contains("<raw-6>"));
    assert!(small.contains("<raw-5>"));
    assert!(!small.contains("<raw-4>"));
    assert!(small.contains("previous-chat"));
    assert!(!small.contains("private-chat"));
    assert!(small.len() < 4600);
    assert!(!small.contains(&"source".repeat(101)));
    let full = compose_initiative(
        &data,
        "agent",
        &None,
        Some("current-chat"),
        false,
        100.0,
        SystemHintProfile::Full,
    )
    .unwrap()
    .unwrap();
    assert!(full.contains("<raw-2>"));
    assert!(!full.contains("<raw-1>"));
}

fn compose_intents(
    intents: &[HintIntent],
    now: f64,
    profile: SystemHintProfile,
) -> Result<Option<String>, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.agent.intents = Some(intents.to_vec());
    turn.runtime.now = now;
    turn.runtime.profile = profile;
    super::operation::simple(SystemHintSection::ActiveIntents, turn)
}

#[allow(clippy::too_many_arguments)]
fn compose_initiative(
    data: &HintInitiative,
    agent: &str,
    space: &Option<String>,
    chat: Option<&str>,
    user: bool,
    now: f64,
    profile: SystemHintProfile,
) -> Result<Option<String>, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.conversation.scope = HintScope {
        agent_id: agent.into(),
        space_id: space.clone(),
    };
    turn.conversation.chat_id = chat.map(str::to_owned);
    turn.runtime.now = now;
    turn.runtime.profile = profile;
    turn.sources.initiatives = true;
    if user {
        turn.conversation.messages.push(HintMessage {
            role: HintMessageRole::User,
            content: Some("Follow up".into()),
        });
    }
    let mut snapshot = data.clone();
    if let Some(preparations) = &mut snapshot.preparations {
        preparations.scope = turn.conversation.scope.key();
    }
    let boundary = super::operation::Boundary::new(move |_, request| match request {
        SystemHintDataRequest::Initiative => SystemHintDataResult::Initiative {
            snapshot: Some(snapshot.clone()),
        },
        SystemHintDataRequest::ValidateKnowledge { .. } => {
            SystemHintDataResult::KnowledgeValidated { valid: true }
        }
        _ => panic!("Unexpected read"),
    });
    super::operation::run(
        super::operation::composer(SystemHintSection::Initiative),
        turn,
        boundary,
    )
}
