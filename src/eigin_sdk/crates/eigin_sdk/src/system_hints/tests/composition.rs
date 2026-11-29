use super::super::*;
use futures::executor::block_on;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Calls {
    log: Mutex<Vec<String>>,
    unavailable: bool,
}

struct Host(Arc<Calls>);

impl SystemHintHost for Host {
    fn start_read(
        &self,
        _: u64,
        scope: HintScope,
        request: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    ) {
        let response = match request {
            SystemHintDataRequest::SkillSearch { query } => {
                assert_eq!(query.limit, 4);
                self.0.log.lock().unwrap().push("skills".into());
                SystemHintDataResult::Skills {
                    result: if self.0.unavailable {
                        HintSkillSearchResult::Unavailable
                    } else {
                        HintSkillSearchResult::Matches {
                            skill_ids: [
                                "unknown", "active", "s0", "s0", "s1", "s2", "s3", "s4", "s5",
                            ]
                            .map(str::to_owned)
                            .to_vec(),
                        }
                    },
                }
            }
            SystemHintDataRequest::Knowledge => {
                self.0.log.lock().unwrap().push("knowledge".into());
                let mut snapshot = super::knowledge::snapshot(&["alice"]);
                snapshot.scope = scope.key();
                SystemHintDataResult::Knowledge {
                    snapshot: Some(snapshot),
                }
            }
            SystemHintDataRequest::Embedding { .. } => {
                self.0.log.lock().unwrap().push("embedding".into());
                SystemHintDataResult::Embedding { vector: vec![] }
            }
            SystemHintDataRequest::GuidanceHistory => {
                self.0.log.lock().unwrap().push("history".into());
                SystemHintDataResult::GuidanceHistory {
                    entries: Some(vec![]),
                }
            }
            SystemHintDataRequest::ValidateKnowledge { .. } => {
                self.0.log.lock().unwrap().push("validate".into());
                SystemHintDataResult::KnowledgeValidated { valid: true }
            }
            SystemHintDataRequest::Initiative => {
                self.0.log.lock().unwrap().push("initiative".into());
                SystemHintDataResult::Initiative {
                    snapshot: Some(super::domain_sections::initiative()),
                }
            }
        };
        completion.succeed(response);
    }

    fn start_effect(
        &self,
        _: u64,
        _: HintScope,
        effect: SystemHintEffect,
        completion: Arc<SystemHintEffectCompletion>,
    ) {
        let response = match effect {
            SystemHintEffect::RecordGuidance { .. } => {
                self.0.log.lock().unwrap().push("record".into());
                SystemHintEffectResult::GuidanceRecorded { accepted: true }
            }
        };
        completion.succeed(response);
    }

    fn cancel_request(&self, _: u64) {}
}

fn skill(id: &str) -> HintSkill {
    HintSkill {
        id: id.into(),
        name: id.into(),
        instruction: "Ask about priorities.".into(),
        summary: "Make plans".into(),
        always_active: false,
        required_capabilities: vec![],
        connection_preset_name: None,
    }
}

fn populated(profile: SystemHintProfile) -> SystemHintTurn {
    let mut turn = super::composer::turn();
    turn.runtime.profile = profile;
    turn.conversation.interaction.language = Some("Dansk".into());
    turn.runtime.environment = Some(SystemHintEnvironment {
        local_year: 2026,
        local_month: 7,
        local_day: 1,
        local_time_display: "Wednesday, 1 July 2026 at 14:00".into(),
        time_zone_display: "CEST".into(),
        time_zone_identifier: Some("Europe/Copenhagen".into()),
        region: Some("DK".into()),
    });
    turn.runtime.model = Some(SystemHintModel {
        model_name: "test-model".into(),
        provider_name: "Test Provider".into(),
        is_local: false,
    });
    turn.conversation.space = Some(SystemHintSpace {
        name: "Holiday".into(),
        instructions: "Keep plans practical.".into(),
    });
    turn.agent.intents = Some(vec![HintIntent {
        content: "Plan a summer holiday".into(),
        tasks: vec![],
        events: vec![],
        schedules: vec![],
    }]);
    let mut planning = skill("planning");
    planning.name = "Planning".into();
    turn.agent.skills = Some(HintSkills {
        catalog: vec![planning],
        active_ids: vec!["planning".into()],
        ..Default::default()
    });
    turn
}

fn compose(
    composer: Arc<SystemHintComposer>,
    turn: SystemHintTurn,
    calls: Arc<Calls>,
) -> Option<String> {
    block_on(SystemHintOperation::new(composer, turn, Box::new(Host(calls))).run())
        .unwrap()
        .map(|hint| hint.render())
}

#[test]
fn composition_owns_flow_notes_and_caps_untrusted_skill_matches() {
    for show_notes in [true, false] {
        let mut turn = populated(SystemHintProfile::Full);
        turn.conversation.messages = vec![HintMessage {
            role: HintMessageRole::User,
            content: Some("Please help make a plan".into()),
        }];
        turn.agent.skills = Some(HintSkills {
            catalog: std::iter::once(skill("active"))
                .chain((0..6).map(|i| skill(&format!("s{i}"))))
                .collect(),
            active_ids: vec!["active".into()],
            ..Default::default()
        });
        turn.agent.skills.as_mut().unwrap().flow = Some(HintFlow {
            name: "Plan".into(),
            stage: 0,
            notes: vec!["Prefer trains".into(), "Travel in July".into()],
            stages: vec![HintFlowStage {
                name: "Explore".into(),
                instructions: "Ask questions.\n".into(),
                show_notes,
            }],
        });
        let calls = Arc::new(Calls::default());
        let output = compose(
            SystemHintComposer::new(
                vec![
                    SystemHintSection::ActiveFlow,
                    SystemHintSection::AvailableSkills,
                ],
                vec![],
            )
            .unwrap(),
            turn,
            calls.clone(),
        )
        .unwrap();
        assert!(output.contains("stage 1 of 1 (\"Explore\")"));
        assert_eq!(
            output.contains(
                "What you've learned so far in this flow:\n- Prefer trains\n- Travel in July"
            ),
            show_notes
        );
        for i in 0..4 {
            assert!(output.contains(&format!("- s{i} (`s{i}`)")));
        }
        assert!(!output.contains("- s4"));
        assert!(!output.contains("- s5"));
        assert!(!output.contains("- active"));
        assert_eq!(*calls.log.lock().unwrap(), ["skills"]);
    }
}

#[test]
fn custom_profiles_order_output_omit_empty_sections_and_reject_duplicates() {
    let composer = SystemHintComposer::new(
        vec![
            SystemHintSection::Language,
            SystemHintSection::Space,
            SystemHintSection::AvailableSkills,
        ],
        vec![],
    )
    .unwrap();
    let calls = Arc::new(Calls::default());
    let output = compose(
        composer.clone(),
        populated(SystemHintProfile::Full),
        calls.clone(),
    )
    .unwrap();
    assert!(output.find("## Language").unwrap() < output.find("## Space").unwrap());
    assert!(!output.contains("Available skills"));
    assert!(compose(composer, populated(SystemHintProfile::Small), calls.clone()).is_none());
    assert!(calls.log.lock().unwrap().is_empty());
    assert!(matches!(
        SystemHintComposer::new(vec![SystemHintSection::Space; 2], vec![]),
        Err(SystemHintError::Configuration { .. })
    ));
}

#[test]
fn full_and_small_compositions_read_only_their_connected_domains() {
    for profile in [SystemHintProfile::Full, SystemHintProfile::Small] {
        let mut turn = populated(profile);
        turn.conversation.chat_id = Some("current-chat".into());
        turn.conversation.interaction.mode = Some(SystemHintInteractionMode::Dictation);
        turn.conversation.interaction.vocabulary = Some(vec![HintVocabularyEntry {
            word: "Alice".into(),
            aliases: vec!["Alyce".into()],
        }]);
        turn.conversation.messages = vec![
            HintMessage {
                role: HintMessageRole::Assistant,
                content: Some("How can I help?".into()),
            },
            HintMessage {
                role: HintMessageRole::User,
                content: Some("Ask Alyce and alice about the summer holiday".into()),
            },
        ];
        turn.agent
            .skills
            .as_mut()
            .unwrap()
            .catalog
            .push(skill("s0"));
        turn.agent.skills.as_mut().unwrap().flow = Some(HintFlow {
            name: "Plan".into(),
            stage: 0,
            notes: vec![],
            stages: vec![HintFlowStage {
                name: "Explore".into(),
                instructions: "Ask questions.".into(),
                show_notes: true,
            }],
        });
        turn.agent.guidance = Some(GuidanceContext {
            bootstrap_complete: true,
            has_spaces: true,
            is_reactive: false,
            proactivity_decided: true,
            capabilities: vec![GuidanceCapability::CoreDocuments],
        });
        turn.sources.knowledge = true;
        turn.sources.initiatives = true;
        let calls = Arc::new(Calls::default());
        let output = compose(
            SystemHintComposer::new(
                system_hint_default_sections(SystemHintProfile::Full),
                system_hint_default_sections(SystemHintProfile::Small),
            )
            .unwrap(),
            turn,
            calls.clone(),
        )
        .unwrap();
        let expected = if profile == SystemHintProfile::Full {
            vec![
                "General info",
                "Seasonal",
                "Space",
                "Language",
                "Interaction mode",
                "Vocabulary hints",
                "Active skills",
                "Active flow",
                "Available skills",
                "Active intents",
                "Other guidance",
                "Related knowledge",
                "Scheduled initiative",
            ]
        } else {
            vec![
                "General info",
                "Language",
                "Space",
                "Interaction mode",
                "Vocabulary hints",
                "Active intents",
                "Related knowledge",
                "Scheduled initiative",
            ]
        };
        assert_eq!(
            output
                .lines()
                .filter_map(|line| line.strip_prefix("## "))
                .collect::<Vec<_>>(),
            expected
        );
        let operations = calls.log.lock().unwrap();
        assert!(operations.iter().any(|call| call == "knowledge"));
        assert!(operations.iter().any(|call| call == "initiative"));
        assert_eq!(
            operations.iter().any(|call| call == "skills"),
            profile == SystemHintProfile::Full
        );
        assert_eq!(
            operations.iter().any(|call| call == "record"),
            profile == SystemHintProfile::Full
        );
        assert_eq!(operations.last().unwrap(), "validate");
    }
}

#[test]
fn unavailable_retrieval_renders_connection_guidance_and_overflow_budget() {
    let mut turn = populated(SystemHintProfile::Full);
    let mut catalog = (0..21).map(|i| skill(&format!("s{i}"))).collect::<Vec<_>>();
    catalog[0].connection_preset_name = Some("Mail MCP".into());
    turn.agent.skills = Some(HintSkills {
        catalog,
        ..Default::default()
    });
    let calls = Arc::new(Calls {
        unavailable: true,
        ..Default::default()
    });
    let output = compose(
        SystemHintComposer::new(vec![SystemHintSection::AvailableSkills], vec![]).unwrap(),
        turn,
        calls,
    )
    .unwrap();
    assert!(output.contains("- s0 (`s0`): Make plans (activating asks to connect Mail MCP)"));
    assert!(output.contains("- s19 (`s19`)"));
    assert!(!output.contains("- s20 (`s20`)"));
    assert!(output.contains("…1 more skills available — call `search_skills` to find one."));
}
