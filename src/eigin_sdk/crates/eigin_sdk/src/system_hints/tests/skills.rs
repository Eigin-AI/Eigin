use super::super::*;

fn skill(id: &str) -> HintSkill {
    HintSkill {
        id: id.into(),
        name: id.into(),
        instruction: "  Instructions.\n".into(),
        summary: "Summary.".into(),
        always_active: false,
        required_capabilities: vec![],
        connection_preset_name: None,
    }
}

#[test]
fn skill_query_policy_selects_last_three_messages_and_first_four_sentences() {
    let skills = HintSkills {
        catalog: vec![skill("mail")],
        ..Default::default()
    };
    let messages = vec![
        Some("Discarded.".into()),
        Some("First. Second.".into()),
        None,
        Some("Third. Fourth. Fifth.".into()),
    ];
    let query = request_skill_query(&skills, &messages, SystemHintProfile::Full).unwrap();
    assert_eq!(query.parts, ["First.", "Second.", "Third.", "Fourth."]);
    assert_eq!(query.eligible_ids, ["mail"]);
    assert_eq!(query.threshold, 0.55);
    assert_eq!(query.limit, 4);
    assert!(query.has_context);
    assert!(request_skill_query(&skills, &messages, SystemHintProfile::Small).is_none());
    let empty = request_skill_query(&skills, &[], SystemHintProfile::Full).unwrap();
    assert_eq!(empty.parts, [""]);
    assert!(!empty.has_context);
}

#[test]
fn custom_role_content_remains_in_skill_queries() {
    let mut turn = super::composer::turn();
    turn.agent.skills = Some(HintSkills {
        catalog: vec![skill("mail")],
        ..Default::default()
    });
    let role = system_hint_message_role("provider:critic".into());
    assert_eq!(
        role,
        HintMessageRole::Other {
            value: "provider:critic".into()
        }
    );
    turn.conversation.messages = vec![HintMessage {
        role,
        content: Some("Find the original message.".into()),
    }];
    let boundary = super::operation::Boundary::new(|_, request| match request {
        SystemHintDataRequest::SkillSearch { query } => {
            assert_eq!(query.parts, ["Find the original message."]);
            SystemHintDataResult::Skills {
                result: HintSkillSearchResult::Matches {
                    skill_ids: vec!["mail".into()],
                },
            }
        }
        _ => panic!("Unexpected read"),
    });
    let output = super::operation::run(
        super::operation::composer(SystemHintSection::AvailableSkills),
        turn,
        boundary,
    )
    .unwrap()
    .unwrap();
    assert!(output.contains("mail (`mail`): Summary."));
}

#[test]
fn eligibility_preserves_connected_and_declined_capability_rules() {
    let mut skills = HintSkills {
        catalog: vec![
            skill("mail"),
            skill("calendar"),
            skill("active"),
            skill("always"),
        ],
        ..Default::default()
    };
    skills.catalog[0].required_capabilities = vec!["email".into(), "contacts".into()];
    skills.catalog[1].required_capabilities = vec!["calendar".into()];
    skills.catalog[3].always_active = true;
    skills.active_ids = vec!["active".into()];
    skills.declined_capabilities = vec!["email".into(), "calendar".into()];
    assert_eq!(eligible(&skills), ["mail"]);
    skills.connected_capabilities.push("calendar".into());
    assert_eq!(eligible(&skills).len(), 2);
    skills.declined_capabilities.push("contacts".into());
    assert_eq!(eligible(&skills), ["calendar"]);
}

#[test]
fn active_instructions_preserve_order_and_unavailable_skills() {
    let mut skills = HintSkills {
        catalog: vec![skill("a"), skill("b")],
        active_ids: vec!["b".into(), "a".into()],
        ..Default::default()
    };
    skills.unavailable_active.push(HintUnavailableSkill {
        name: "b".into(),
        reason: "Session expired".into(),
    });
    assert_eq!(
        compose_active(&skills, SystemHintProfile::Full).unwrap(),
        "### b\n\nInstructions.\n\n### a\n\nInstructions.\n\nb is currently unavailable (Session expired)."
    );
    assert!(compose_active(&skills, SystemHintProfile::Small).is_none());
    skills.active_ids.clear();
    assert_eq!(
        compose_active(&skills, SystemHintProfile::Full).unwrap(),
        "b is currently unavailable (Session expired)."
    );
}

#[test]
fn retrieval_empty_unavailable_and_untrusted_ids_have_distinct_behavior() {
    let skills = HintSkills {
        catalog: (0..22).map(|i| skill(&format!("s{i}"))).collect(),
        ..Default::default()
    };
    let fallback = compose_available(
        &skills,
        &HintSkillSearchResult::Unavailable,
        false,
        SystemHintProfile::Full,
    )
    .unwrap()
    .unwrap();
    assert!(fallback.contains("- s19 (`s19`): Summary."));
    assert!(!fallback.contains("- s20"));
    assert!(fallback.contains("…2 more skills available"));
    assert!(
        compose_available(
            &skills,
            &HintSkillSearchResult::Matches { skill_ids: vec![] },
            true,
            SystemHintProfile::Full,
        )
        .unwrap()
        .is_none()
    );
    assert!(
        compose_available(
            &skills,
            &HintSkillSearchResult::Unavailable,
            true,
            SystemHintProfile::Small,
        )
        .unwrap()
        .is_none()
    );
    let matches = HintSkillSearchResult::Matches {
        skill_ids: vec!["s21".into(), "unauthorized".into(), "s21".into()],
    };
    let output = compose_available(&skills, &matches, true, SystemHintProfile::Full)
        .unwrap()
        .unwrap();
    assert_eq!(output.matches("- s21").count(), 1);
    assert!(!output.contains("unauthorized"));
    assert!(
        compose_available(&skills, &matches, false, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
}

#[test]
fn connection_copy_uses_catalog_order_and_preset_names() {
    let mut skills = HintSkills {
        catalog: vec![skill("mail")],
        ..Default::default()
    };
    skills.catalog[0].required_capabilities = vec!["contacts".into(), "email".into()];
    skills.capability_providers = vec![
        HintCapabilityProviders {
            capability: "email".into(),
            provider_names: vec!["Google".into(), "Microsoft".into()],
        },
        HintCapabilityProviders {
            capability: "contacts".into(),
            provider_names: vec!["Apple Contacts".into()],
        },
    ];
    let render = |skills: &HintSkills| {
        compose_available(
            skills,
            &HintSkillSearchResult::Unavailable,
            true,
            SystemHintProfile::Full,
        )
        .unwrap()
        .unwrap()
    };
    assert!(
        render(&skills)
            .contains("(activating asks to connect Google or Microsoft and Apple Contacts)")
    );
    skills.connected_capabilities.push("email".into());
    assert!(render(&skills).contains("(activating asks to connect Apple Contacts)"));
    skills.catalog[0].connection_preset_name = Some("Mail MCP".into());
    assert!(render(&skills).contains("(activating asks to connect Mail MCP)"));
}

#[test]
fn flow_checks_stage_and_profile_and_preserves_instructions() {
    let mut flow = HintFlow {
        notes: vec![],
        name: "Plan".into(),
        stage: 0,
        stages: vec![HintFlowStage {
            show_notes: false,
            name: "Explore".into(),
            instructions: "Ask questions.\n".into(),
        }],
    };
    assert_eq!(
        compose_flow(&flow, SystemHintProfile::Full)
            .unwrap()
            .unwrap(),
        "You're in the middle of the \"Plan\" flow, stage 1 of 1 (\"Explore\"). Follow these instructions, and call advance_flow once you're ready to move on:\n\nAsk questions.\n"
    );
    assert!(
        compose_flow(&flow, SystemHintProfile::Small)
            .unwrap()
            .is_none()
    );
    flow.stage = 1;
    assert!(
        compose_flow(&flow, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
}

fn copy_skills(skills: &HintSkills) -> HintSkills {
    HintSkills {
        flow: None,
        catalog: skills.catalog.clone(),
        active_ids: skills.active_ids.clone(),
        connected_capabilities: skills.connected_capabilities.clone(),
        declined_capabilities: skills.declined_capabilities.clone(),
        capability_providers: skills.capability_providers.clone(),
        unavailable_active: skills.unavailable_active.clone(),
    }
}

fn request_skill_query(
    skills: &HintSkills,
    messages: &[Option<String>],
    profile: SystemHintProfile,
) -> Option<HintSkillQuery> {
    let query = std::sync::Arc::new(std::sync::Mutex::new(None));
    let capture = query.clone();
    let boundary = super::operation::Boundary::new(move |_, request| match request {
        SystemHintDataRequest::SkillSearch { query } => {
            *capture.lock().unwrap() = Some(query);
            SystemHintDataResult::Skills {
                result: HintSkillSearchResult::Unavailable,
            }
        }
        _ => panic!("Unexpected read"),
    });
    let mut turn = super::composer::turn();
    turn.agent.skills = Some(copy_skills(skills));
    turn.runtime.profile = profile;
    turn.conversation.messages = messages
        .iter()
        .map(|content| HintMessage {
            role: HintMessageRole::User,
            content: content.clone(),
        })
        .collect();
    super::operation::run(
        super::operation::composer(SystemHintSection::AvailableSkills),
        turn,
        boundary,
    )
    .unwrap();
    query.lock().unwrap().take()
}

fn eligible(skills: &HintSkills) -> Vec<String> {
    request_skill_query(skills, &[], SystemHintProfile::Full)
        .map(|query| query.eligible_ids)
        .unwrap_or_default()
}

fn compose_active(skills: &HintSkills, profile: SystemHintProfile) -> Option<String> {
    let mut turn = super::composer::turn();
    turn.agent.skills = Some(copy_skills(skills));
    turn.runtime.profile = profile;
    super::operation::simple(SystemHintSection::ActiveSkills, turn).unwrap()
}

fn compose_available(
    skills: &HintSkills,
    result: &HintSkillSearchResult,
    has_context: bool,
    profile: SystemHintProfile,
) -> Result<Option<String>, SystemHintError> {
    let result = result.clone();
    let boundary = super::operation::Boundary::new(move |_, request| match request {
        SystemHintDataRequest::SkillSearch { .. } => SystemHintDataResult::Skills {
            result: result.clone(),
        },
        _ => panic!("Unexpected read"),
    });
    let mut turn = super::composer::turn();
    turn.agent.skills = Some(copy_skills(skills));
    turn.runtime.profile = profile;
    if has_context {
        turn.conversation.messages.push(HintMessage {
            role: HintMessageRole::User,
            content: Some("Help with this task".into()),
        });
    }
    super::operation::run(
        super::operation::composer(SystemHintSection::AvailableSkills),
        turn,
        boundary,
    )
}

fn compose_flow(
    flow: &HintFlow,
    profile: SystemHintProfile,
) -> Result<Option<String>, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.agent.skills = Some(HintSkills::default());
    turn.agent.skills.as_mut().unwrap().flow = Some(flow.clone());
    turn.runtime.profile = profile;
    super::operation::simple(SystemHintSection::ActiveFlow, turn)
}
