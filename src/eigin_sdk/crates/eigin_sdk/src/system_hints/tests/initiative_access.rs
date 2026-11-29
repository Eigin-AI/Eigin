use super::super::*;
use futures::executor::block_on;
use std::sync::Arc;

struct Provider {
    valid: bool,
}

impl SystemHintHost for Provider {
    fn start_read(
        &self,
        _: u64,
        scope: HintScope,
        request: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    ) {
        let response = match request {
            SystemHintDataRequest::Initiative => {
                let mut initiative = super::domain_sections::initiative();
                initiative.preparations = Some(super::preparations::snapshot(
                    scope.key(),
                    &initiative.occurrence.intent_ids[0],
                    vec![(
                        "secret".into(),
                        90,
                        "private source".into(),
                        "private finding".into(),
                    )],
                ));
                SystemHintDataResult::Initiative {
                    snapshot: Some(initiative),
                }
            }
            SystemHintDataRequest::ValidateKnowledge { access_revision } => {
                assert_eq!(access_revision, "captured");
                SystemHintDataResult::KnowledgeValidated { valid: self.valid }
            }
            _ => panic!("Initial initiative must not need related-knowledge hydration"),
        };
        completion.succeed(response);
    }

    fn cancel_request(&self, _: u64) {}

    fn start_effect(
        &self,
        _: u64,
        _: HintScope,
        _: SystemHintEffect,
        _: Arc<SystemHintEffectCompletion>,
    ) {
        panic!("Unexpected effect");
    }
}

#[test]
fn initiative_findings_are_validated_without_a_user_message_or_knowledge_section() {
    for valid in [true, false] {
        let composer =
            SystemHintComposer::new(vec![SystemHintSection::Initiative], vec![]).unwrap();
        let turn = SystemHintTurn {
            conversation: HintConversation {
                scope: HintScope {
                    agent_id: "agent".into(),
                    space_id: None,
                },
                chat_id: Some("current-chat".into()),
                messages: vec![],
                space: None,
                interaction: HintInteraction {
                    language: None,
                    mode: None,
                    vocabulary: None,
                },
            },
            runtime: HintRuntime {
                locale: "en".into(),
                now: 100.0,
                profile: SystemHintProfile::Full,
                environment: None,
                model: None,
            },
            agent: HintAgentContext {
                skills: None,
                intents: None,
                guidance: None,
            },
            sources: HintSources {
                knowledge: false,
                initiatives: true,
            },
        };
        let output =
            block_on(SystemHintOperation::new(composer, turn, Box::new(Provider { valid })).run())
                .unwrap()
                .unwrap()
                .render();
        assert!(output.contains("Check the weather."));
        assert_eq!(output.contains("private finding"), valid);
        assert_eq!(output.contains("private source"), valid);
    }
}
