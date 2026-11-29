use super::super::*;
use super::{
    composer::turn,
    operation::{self, Boundary},
};
use crate::knowledge::{KnowledgeSource, KnowledgeWorkspace};
use std::sync::Arc;

fn connection_turn(locale: &str) -> SystemHintTurn {
    let mut turn = turn();
    turn.runtime.locale = locale.into();
    turn.agent.skills = Some(HintSkills {
        catalog: vec![HintSkill {
            id: "connect".into(),
            name: "Connect".into(),
            instruction: String::new(),
            summary: "Connect services".into(),
            always_active: false,
            required_capabilities: vec!["mail".into(), "calendar".into()],
            connection_preset_name: None,
        }],
        capability_providers: [("mail", "Mail"), ("calendar", "Calendar")]
            .map(|(capability, name)| HintCapabilityProviders {
                capability: capability.into(),
                provider_names: vec![name.into()],
            })
            .to_vec(),
        ..Default::default()
    });
    turn
}

#[test]
fn conjunction_lists_follow_the_supplied_locale_and_use_locale_fallback() {
    for (locale, expected) in [
        ("en", "Mail and Calendar"),
        ("da-DK", "Mail og Calendar"),
        ("zz-ZZ", "Mail, Calendar"),
    ] {
        let host = Boundary::new(|_, request| match request {
            SystemHintDataRequest::SkillSearch { .. } => SystemHintDataResult::Skills {
                result: HintSkillSearchResult::Unavailable,
            },
            _ => panic!("Unexpected read"),
        });
        let output = operation::run(
            operation::composer(SystemHintSection::AvailableSkills),
            connection_turn(locale),
            host,
        )
        .unwrap()
        .unwrap();
        assert!(output.contains(expected), "{locale}: {output}");
    }
}

#[test]
fn invalid_locale_does_not_reset_scope_or_advance_mode_state() {
    let composer = operation::composer(SystemHintSection::InteractionMode);
    operation::run(composer.clone(), turn(), Boundary::disconnected()).unwrap();
    let mut invalid = turn();
    invalid.runtime.locale = "not a locale".into();
    invalid.conversation.scope.agent_id = "another-agent".into();
    invalid.conversation.interaction.mode = Some(SystemHintInteractionMode::LiveCall);
    assert!(matches!(
        operation::run(composer.clone(), invalid, Boundary::disconnected()),
        Err(SystemHintError::Configuration { .. })
    ));
    let output = operation::run(composer, turn(), Boundary::disconnected())
        .unwrap()
        .unwrap();
    assert_eq!(output, "User is in text chat.");
}

#[test]
fn complex_script_word_boundaries_find_mentions_inside_unspaced_names() {
    for (name, mention) in [("こんにちは世界", "こんにちは"), ("ทุกสองสัปดาห์", "ทุกสอง")]
    {
        let mut turn = turn();
        turn.sources.knowledge = true;
        turn.conversation.messages = vec![HintMessage {
            role: HintMessageRole::User,
            content: Some(format!("Tell me about {mention}")),
        }];
        let workspace = Arc::new(KnowledgeWorkspace::new(vec![
            KnowledgeSource { id: "schema".into(), path: "schema.firm".into(), read_only: true, content: "schema actor { field { name = \"name\" type = \"string\" required = true } }".into() },
            KnowledgeSource { id: "person".into(), path: "person.firm".into(), read_only: false, content: format!("actor target {{ name = {} }}", serde_json::to_string(name).unwrap()) },
        ]).unwrap());
        let host = Boundary::new(move |scope, request| match request {
            SystemHintDataRequest::Knowledge => SystemHintDataResult::Knowledge {
                snapshot: Some(AuthorizedKnowledgeSnapshot {
                    workspace: workspace.clone(),
                    metadata: vec![],
                    scope: scope.key(),
                    access_revision: "1".into(),
                }),
            },
            SystemHintDataRequest::Embedding { .. } => {
                SystemHintDataResult::Embedding { vector: vec![] }
            }
            SystemHintDataRequest::ValidateKnowledge { .. } => {
                SystemHintDataResult::KnowledgeValidated { valid: true }
            }
            _ => panic!("Unexpected read"),
        });
        let output = operation::run(
            operation::composer(SystemHintSection::RelatedKnowledge),
            turn,
            host,
        )
        .unwrap()
        .unwrap();
        assert!(output.contains("actor.target"), "{name}: {output}");
    }
}

#[test]
fn sentence_queries_preserve_unicode_and_use_shared_boundaries() {
    for (text, expected) in [
        (
            "Dr. Smith left. Cafe\u{301}. Next! Fifth?",
            vec!["Dr.", "Smith left.", "Cafe\u{301}.", "Next!"],
        ),
        (
            "Hr. Jensen gik. Æbler? Ja! Mere.",
            vec!["Hr.", "Jensen gik.", "Æbler?", "Ja!"],
        ),
        (
            "こんにちは世界。次の文です。",
            vec!["こんにちは世界。", "次の文です。"],
        ),
    ] {
        let mut turn = connection_turn("en");
        turn.conversation.messages = vec![HintMessage {
            role: HintMessageRole::User,
            content: Some(text.into()),
        }];
        let host = Boundary::new(move |_, request| match request {
            SystemHintDataRequest::SkillSearch { query } => {
                assert_eq!(query.parts, expected);
                SystemHintDataResult::Skills {
                    result: HintSkillSearchResult::Unavailable,
                }
            }
            _ => panic!("Unexpected read"),
        });
        operation::run(
            operation::composer(SystemHintSection::AvailableSkills),
            turn,
            host,
        )
        .unwrap();
    }
}
