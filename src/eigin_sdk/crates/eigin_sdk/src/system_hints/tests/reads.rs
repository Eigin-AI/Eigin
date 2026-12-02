use super::super::*;
use crate::knowledge::{KnowledgeSource, KnowledgeWorkspace};
use futures::executor::block_on;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
enum Failure {
    None,
    Acquisition,
    Validation,
    Revoked,
}

struct Provider {
    failure: Failure,
    snapshot_scope: Option<String>,
}

impl SystemHintHost for Provider {
    fn start_read(
        &self,
        _: u64,
        scope: HintScope,
        request: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    ) {
        match request {
            SystemHintDataRequest::Knowledge => {
                if matches!(self.failure, Failure::Acquisition) {
                    completion.fail("temporarily unavailable".into());
                    return;
                }
                let workspace=KnowledgeWorkspace::new(vec![
                    KnowledgeSource {id:"schema".into(),path:"schema.firm".into(),read_only:true,content:"schema actor { field { name = \"name\" type = \"string\" required = true } }".into()},
                    KnowledgeSource {id:"alice".into(),path:"alice.firm".into(),read_only:false,content:"actor alice { name = \"Alice\" }".into()},
                ]).unwrap();
                completion.succeed(SystemHintDataResult::Knowledge {
                    snapshot: Some(AuthorizedKnowledgeSnapshot {
                        workspace: Arc::new(workspace),
                        metadata: vec![],
                        scope: self.snapshot_scope.clone().unwrap_or_else(|| scope.key()),
                        access_revision: "1".into(),
                    }),
                });
            }
            SystemHintDataRequest::Embedding { .. } => {
                completion.succeed(SystemHintDataResult::Embedding { vector: vec![] });
            }
            SystemHintDataRequest::ValidateKnowledge { .. } => {
                if matches!(self.failure, Failure::Validation) {
                    completion.fail("temporary validation failure".into());
                } else {
                    completion.succeed(SystemHintDataResult::KnowledgeValidated {
                        valid: !matches!(self.failure, Failure::Revoked),
                    });
                }
            }
            _ => panic!("unexpected request"),
        }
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

fn turn(text: &str) -> SystemHintTurn {
    SystemHintTurn {
        conversation: HintConversation {
            scope: HintScope {
                agent_id: "agent".into(),
                space_id: None,
            },
            chat_id: None,
            messages: vec![HintMessage {
                role: HintMessageRole::User,
                content: Some(text.into()),
            }],
            space: None,
            interaction: HintInteraction {
                language: Some("Danish".into()),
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
            knowledge: true,
            initiatives: false,
        },
    }
}

fn run(composer: Arc<SystemHintComposer>, text: &str, failure: Failure) -> String {
    block_on(
        SystemHintOperation::new(
            composer,
            turn(text),
            Box::new(Provider {
                failure,
                snapshot_scope: None,
            }),
        )
        .run(),
    )
    .unwrap()
    .unwrap()
    .render()
}

#[test]
fn transient_failures_withhold_knowledge_without_erasing_retention_or_aborting_turn() {
    for failure in [Failure::Acquisition, Failure::Validation] {
        let composer = SystemHintComposer::new(
            vec![
                SystemHintSection::Language,
                SystemHintSection::RelatedKnowledge,
            ],
            vec![],
        )
        .unwrap();
        assert!(
            run(composer.clone(), "tell me about alice", Failure::None).contains("actor.alice")
        );
        let failed = run(composer.clone(), "yes", failure);
        assert!(failed.contains("Danish"));
        assert!(!failed.contains("actor.alice"));
        assert!(run(composer.clone(), "yes", Failure::None).contains("actor.alice"));
        assert!(!run(composer, "yes", Failure::None).contains("actor.alice"));
    }
}

#[test]
fn confirmed_revocation_clears_retention_but_other_sections_survive() {
    let composer = SystemHintComposer::new(
        vec![
            SystemHintSection::Language,
            SystemHintSection::RelatedKnowledge,
        ],
        vec![],
    )
    .unwrap();
    run(composer.clone(), "tell me about alice", Failure::None);
    assert!(!run(composer.clone(), "yes", Failure::Revoked).contains("actor.alice"));
    assert!(!run(composer, "yes", Failure::None).contains("actor.alice"));
}

#[test]
fn structured_scope_keys_distinguish_delimiters_and_missing_space() {
    let a = HintScope {
        agent_id: "a:b".into(),
        space_id: Some("c".into()),
    };
    let b = HintScope {
        agent_id: "a".into(),
        space_id: Some("b:c".into()),
    };
    assert_ne!(a.key(), b.key());
    assert_ne!(
        HintScope {
            agent_id: "a".into(),
            space_id: None
        }
        .key(),
        HintScope {
            agent_id: "a".into(),
            space_id: Some("".into())
        }
        .key()
    );
    let composer =
        SystemHintComposer::new(vec![SystemHintSection::RelatedKnowledge], vec![]).unwrap();
    let mut input = turn("tell me about alice");
    input.conversation.scope = a;
    let operation = SystemHintOperation::new(
        composer,
        input,
        Box::new(Provider {
            failure: Failure::None,
            snapshot_scope: Some(b.key()),
        }),
    );
    assert!(matches!(
        block_on(operation.run()),
        Err(SystemHintError::AccessChanged)
    ));
}

struct GuidanceProvider(Arc<Mutex<Vec<GuidanceHistoryEntry>>>);

impl SystemHintHost for GuidanceProvider {
    fn start_read(
        &self,
        _: u64,
        _: HintScope,
        request: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    ) {
        let response = match request {
            SystemHintDataRequest::GuidanceHistory => SystemHintDataResult::GuidanceHistory {
                entries: Some(self.0.lock().unwrap().clone()),
            },
            _ => panic!("unexpected request"),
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
            SystemHintEffect::RecordGuidance { expected, delivery } => {
                let mut history = self.0.lock().unwrap();
                assert_eq!(
                    history.iter().find(|e| e.id == delivery.id),
                    expected.as_ref()
                );
                history.retain(|e| e.id != delivery.id);
                history.push(delivery);
                SystemHintEffectResult::GuidanceRecorded { accepted: true }
            }
        };
        completion.succeed(response);
    }

    fn cancel_request(&self, _: u64) {}
}

#[test]
fn disconnected_domains_suppress_guidance_and_flow_even_with_inconsistent_values() {
    let composer = SystemHintComposer::new(
        vec![
            SystemHintSection::ActiveFlow,
            SystemHintSection::ChatGuidance,
        ],
        vec![],
    )
    .unwrap();
    let mut input = turn("hello");
    input.sources.knowledge = false;
    input.agent.guidance = Some(GuidanceContext {
        bootstrap_complete: true,
        has_spaces: true,
        is_reactive: true,
        proactivity_decided: false,
        capabilities: vec![
            GuidanceCapability::Knowledge,
            GuidanceCapability::Configuration,
            GuidanceCapability::Initiatives,
        ],
    });
    input
        .conversation
        .messages
        .extend((0..5).map(|_| HintMessage {
            role: HintMessageRole::Assistant,
            content: Some("Context".into()),
        }));
    let history = Arc::new(Mutex::new(vec![]));
    assert!(
        block_on(
            SystemHintOperation::new(composer, input, Box::new(GuidanceProvider(history.clone())))
                .run()
        )
        .unwrap()
        .is_none()
    );
    assert!(history.lock().unwrap().is_empty());
}

#[test]
fn rejected_scope_does_not_restore_retained_context_on_retry() {
    let composer = SystemHintComposer::new(
        vec![
            SystemHintSection::Language,
            SystemHintSection::RelatedKnowledge,
        ],
        vec![],
    )
    .unwrap();
    assert!(run(composer.clone(), "tell me about alice", Failure::None).contains("actor.alice"));
    let rejected = SystemHintOperation::new(
        composer.clone(),
        turn("yes"),
        Box::new(Provider {
            failure: Failure::None,
            snapshot_scope: Some("different scope".into()),
        }),
    );
    assert!(matches!(
        block_on(rejected.run()),
        Err(SystemHintError::AccessChanged)
    ));
    assert!(!run(composer, "yes", Failure::None).contains("actor.alice"));
}
