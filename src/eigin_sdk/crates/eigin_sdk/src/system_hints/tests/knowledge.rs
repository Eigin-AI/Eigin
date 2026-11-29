use std::sync::Arc;

use super::super::*;
use crate::knowledge::{KnowledgeMemory, KnowledgeSource, KnowledgeWorkspace};

pub(super) fn snapshot(people: &[&str]) -> AuthorizedKnowledgeSnapshot {
    let mut sources = vec![KnowledgeSource { id: "schema".into(), path: "schemas/actor.firm".into(), read_only: true,
        content: "schema actor { field { name = \"name\" type = \"string\" required = true } field { name = \"friend\" type = \"reference\" required = false } }".into() }];
    for person in people {
        sources.push(KnowledgeSource {
            id: person.to_string(),
            path: format!("knowledge/actor/{person}.firm"),
            read_only: false,
            content: format!("actor {person} {{ name = \"{person}\" }}"),
        });
    }
    AuthorizedKnowledgeSnapshot {
        workspace: Arc::new(KnowledgeWorkspace::new(sources).unwrap()),
        metadata: vec![],
        scope: HintScope {
            agent_id: "agent-a".into(),
            space_id: Some("space-a".into()),
        }
        .key(),
        access_revision: "1".into(),
    }
}

#[test]
fn knowledge_gate_prevents_reads_for_trivial_messages() {
    let snapshot = snapshot(&["bob"]);
    let mut session = KnowledgeSession::default();
    for query in ["hello bob", "averylongword indeed", "hi"] {
        assert!(
            session
                .render(Some(query), &snapshot, SystemHintProfile::Full)
                .unwrap()
                .is_none()
        );
    }
    assert!(session.requests.lock().unwrap().is_empty());
    assert!(
        session
            .render(
                Some("tell me about bob"),
                &snapshot,
                SystemHintProfile::Full
            )
            .unwrap()
            .is_some()
    );
    assert!(
        session
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request == "knowledge")
    );
}

#[test]
fn mention_search_uses_workspace_and_excludes_expired_metadata() {
    let mut snapshot = snapshot(&["alice", "bob", "charlie", "daniel"]);
    let mut session = KnowledgeSession::default();
    let output = session
        .render(
            Some("alice bob charlie daniel"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap()
        .unwrap();
    assert!(output.find("**actor.alice**").unwrap() < output.find("**actor.bob**").unwrap());
    assert!(output.find("**actor.bob**").unwrap() < output.find("**actor.charlie**").unwrap());
    assert!(!output.contains("**actor.daniel**"));
    snapshot.metadata.push(KnowledgeSnapshotMetadata {
        qualified_id: "actor.alice".into(),
        memory: KnowledgeMemory {
            source_id: "alice".into(),
            embedding: vec![1.0],
            access_count: 0.0,
            last_accessed_at: None,
            importance: 0.5,
            expired: true,
            chat_id: None,
        },
    });
    let output = session
        .render(
            Some("alice bob charlie daniel"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap()
        .unwrap();
    assert!(!output.contains("**actor.alice**"));
    assert!(output.contains("**actor.daniel**"));
}

#[test]
fn knowledge_survives_two_stale_turns_and_missing_user_does_not_age() {
    let snapshot = snapshot(&["alice"]);
    let mut state = KnowledgeSession::default();
    let output = state
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap()
        .unwrap();
    assert!(output.contains("- **actor.alice** — alice"));
    for _ in 0..5 {
        assert!(
            state
                .render(None, &snapshot, SystemHintProfile::Full)
                .unwrap()
                .is_none()
        );
    }
    for _ in 0..2 {
        assert!(
            state
                .render(Some("yes"), &snapshot, SystemHintProfile::Full)
                .unwrap()
                .is_some()
        );
    }
    assert!(
        state
            .render(Some("yes"), &snapshot, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
}

#[test]
fn small_profile_preserves_actual_three_entry_limit() {
    let snapshot = snapshot(&["alice", "bob", "charlie", "daniel"]);
    let mut state = KnowledgeSession::default();
    let output = state
        .render(
            Some("alice bob charlie daniel"),
            &snapshot,
            SystemHintProfile::Small,
        )
        .unwrap()
        .unwrap();
    assert_eq!(output, "- alice\n- bob\n- charlie");
}

#[test]
fn knowledge_scope_change_revocation_and_disconnect_remove_retained_content() {
    let mut snapshot = snapshot(&["alice", "bob"]);
    let mut state = KnowledgeSession::default();
    state
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap();
    state.scope = HintScope {
        agent_id: "agent-b".into(),
        space_id: Some("space-b".into()),
    };
    snapshot.scope = state.scope.key();
    assert!(
        state
            .render(Some("yes"), &snapshot, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    state
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap();
    state.disconnect();
    assert!(
        state
            .render(Some("yes"), &snapshot, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    state
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap();
    snapshot.workspace = snapshot.workspace.removing_source("alice".into()).unwrap();
    snapshot.access_revision = "2".into();
    assert!(
        state
            .render(Some("yes"), &snapshot, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
}

#[test]
fn relationships_are_hydrated_from_graph_and_removed_after_revocation() {
    let mut snapshot = snapshot(&["alice", "bob"]);
    snapshot.workspace = snapshot
        .workspace
        .replacing_source(KnowledgeSource {
            id: "alice".into(),
            path: "knowledge/actor/alice.firm".into(),
            read_only: false,
            content: "actor alice { name = \"Alice\" friend = actor.bob }".into(),
        })
        .unwrap();
    let mut state = KnowledgeSession::default();
    let output = state
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap()
        .unwrap();
    assert!(output.contains("Related: actor.bob"));
    snapshot.workspace = snapshot.workspace.removing_source("bob".into()).unwrap();
    snapshot.access_revision = "2".into();
    let output = state
        .render(Some("yes"), &snapshot, SystemHintProfile::Full)
        .unwrap()
        .unwrap();
    assert!(!output.contains("actor.bob"));
}

#[test]
fn ordinary_edits_do_not_refresh_stale_content_without_a_new_match() {
    let mut snapshot = snapshot(&["alice", "bob"]);
    let mut state = KnowledgeSession::default();
    state
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap();
    snapshot.workspace = snapshot
        .workspace
        .replacing_source(KnowledgeSource {
            id: "alice".into(),
            path: "knowledge/actor/alice.firm".into(),
            read_only: false,
            content: "actor alice { name = \"Changed name\" friend = actor.bob }".into(),
        })
        .unwrap();
    let stale = state
        .render(Some("yes"), &snapshot, SystemHintProfile::Full)
        .unwrap()
        .unwrap();
    assert!(stale.contains("— alice"));
    assert!(!stale.contains("Changed name"));
    assert!(!stale.contains("Related:"));
    let refreshed = state
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap()
        .unwrap();
    assert!(refreshed.contains("Changed name"));
    assert!(refreshed.contains("Related: actor.bob"));
}

#[test]
fn expired_relationships_are_removed_before_caps_on_retained_and_fresh_matches() {
    let mut snapshot = snapshot(&["alice", "bob", "charlie", "daniel", "erik"]);
    for person in ["bob", "charlie", "daniel", "erik"] {
        snapshot.workspace = snapshot
            .workspace
            .replacing_source(KnowledgeSource {
                id: person.into(),
                path: format!("knowledge/actor/{person}.firm"),
                read_only: false,
                content: format!("actor {person} {{ name = \"{person}\" friend = actor.alice }}"),
            })
            .unwrap();
    }
    let mut session = KnowledgeSession::default();
    let first = session
        .render(
            Some("tell me about alice"),
            &snapshot,
            SystemHintProfile::Full,
        )
        .unwrap()
        .unwrap();
    assert!(first.contains("(+1 more)"));
    for person in ["bob", "charlie"] {
        snapshot.metadata.push(KnowledgeSnapshotMetadata {
            qualified_id: format!("actor.{person}"),
            memory: KnowledgeMemory {
                source_id: person.into(),
                embedding: vec![],
                access_count: 0.0,
                last_accessed_at: None,
                importance: 0.5,
                expired: true,
                chat_id: None,
            },
        });
        assert!(
            snapshot
                .workspace
                .get_entity("actor".into(), person.into())
                .is_some()
        );
    }
    snapshot.access_revision = "2".into();
    for query in ["yes", "tell me about alice"] {
        let output = session
            .render(Some(query), &snapshot, SystemHintProfile::Full)
            .unwrap()
            .unwrap();
        assert!(!output.contains("actor.bob"));
        assert!(!output.contains("actor.charlie"));
        assert!(output.contains("actor.daniel"));
        assert!(output.contains("actor.erik"));
        assert!(!output.contains("(+"));
    }
}

struct KnowledgeSession {
    composer: Arc<SystemHintComposer>,
    scope: HintScope,
    requests: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Default for KnowledgeSession {
    fn default() -> Self {
        Self {
            composer: super::operation::composer(SystemHintSection::RelatedKnowledge),
            scope: HintScope {
                agent_id: "agent-a".into(),
                space_id: Some("space-a".into()),
            },
            requests: Arc::default(),
        }
    }
}

impl KnowledgeSession {
    fn render(
        &mut self,
        query: Option<&str>,
        snapshot: &AuthorizedKnowledgeSnapshot,
        profile: SystemHintProfile,
    ) -> Result<Option<String>, SystemHintError> {
        let mut turn = super::composer::turn();
        turn.conversation.scope = self.scope.clone();
        turn.runtime.profile = profile;
        turn.sources.knowledge = true;
        if let Some(text) = query {
            turn.conversation.messages.push(HintMessage {
                role: HintMessageRole::User,
                content: Some(text.into()),
            });
        }
        let workspace = snapshot.workspace.clone();
        let metadata = snapshot.metadata.clone();
        let scope = snapshot.scope.clone();
        let access_revision = snapshot.access_revision.clone();
        let requests = self.requests.clone();
        let boundary = super::operation::Boundary::new(move |_, request| match request {
            SystemHintDataRequest::Knowledge => {
                requests.lock().unwrap().push("knowledge".into());
                SystemHintDataResult::Knowledge {
                    snapshot: Some(AuthorizedKnowledgeSnapshot {
                        workspace: workspace.clone(),
                        metadata: metadata.clone(),
                        scope: scope.clone(),
                        access_revision: access_revision.clone(),
                    }),
                }
            }
            SystemHintDataRequest::Embedding { .. } => {
                requests.lock().unwrap().push("embedding".into());
                SystemHintDataResult::Embedding { vector: vec![] }
            }
            SystemHintDataRequest::ValidateKnowledge { .. } => {
                requests.lock().unwrap().push("validate".into());
                SystemHintDataResult::KnowledgeValidated { valid: true }
            }
            _ => panic!("Unexpected read"),
        });
        super::operation::run(self.composer.clone(), turn, boundary)
    }

    fn disconnect(&mut self) {
        let mut turn = super::composer::turn();
        turn.conversation.scope = self.scope.clone();
        turn.sources.knowledge = false;
        turn.conversation.messages.push(HintMessage {
            role: HintMessageRole::User,
            content: Some("yes".into()),
        });
        assert!(
            super::operation::run(
                self.composer.clone(),
                turn,
                super::operation::Boundary::disconnected()
            )
            .unwrap()
            .is_none()
        );
    }
}
