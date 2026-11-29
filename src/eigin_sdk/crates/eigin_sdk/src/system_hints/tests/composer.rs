use super::super::*;
use futures::{FutureExt, executor::block_on, poll};
use std::sync::{Arc, Mutex};

pub(super) fn turn() -> SystemHintTurn {
    SystemHintTurn {
        conversation: HintConversation {
            scope: HintScope {
                agent_id: "agent".into(),
                space_id: None,
            },
            chat_id: None,
            messages: vec![],
            space: None,
            interaction: HintInteraction {
                language: Some("Danish".into()),
                mode: Some(SystemHintInteractionMode::Text),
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
            initiatives: false,
        },
    }
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Option<Arc<SystemHintReadCompletion>>>,
    cancelled: Mutex<Vec<u64>>,
}

struct Host(Arc<Shared>);

impl SystemHintHost for Host {
    fn start_read(
        &self,
        _: u64,
        _: HintScope,
        _: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    ) {
        *self.0.pending.lock().unwrap() = Some(completion);
    }

    fn cancel_request(&self, id: u64) {
        self.0.cancelled.lock().unwrap().push(id);
    }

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

fn operation(
    composer: Arc<SystemHintComposer>,
    turn: SystemHintTurn,
    shared: Arc<Shared>,
) -> Arc<SystemHintOperation> {
    SystemHintOperation::new(composer, turn, Box::new(Host(shared)))
}

#[test]
fn configured_partial_host_assembles_without_reads_and_keeps_mode_state() {
    let composer = SystemHintComposer::new(
        vec![
            SystemHintSection::Language,
            SystemHintSection::InteractionMode,
        ],
        vec![],
    )
    .unwrap();
    let shared = Arc::new(Shared::default());
    let first = block_on(operation(composer.clone(), turn(), shared.clone()).run())
        .unwrap()
        .unwrap();
    assert_eq!(
        first.render(),
        "<system_hint>\n## Language\n\nThe user prefers you speak in Danish.\n\n## Interaction mode\n\nThe user is in text chat. You may use formatting, markdown, lists, and code blocks as appropriate.\n</system_hint>"
    );
    let second = block_on(operation(composer, turn(), shared.clone()).run())
        .unwrap()
        .unwrap();
    assert!(
        second
            .render()
            .ends_with("User is in text chat.\n</system_hint>")
    );
    assert!(shared.pending.lock().unwrap().is_none());
}

#[test]
fn cancellation_wakes_pending_reads_rejects_late_results_and_releases_lease() {
    block_on(async {
        let composer =
            SystemHintComposer::new(vec![SystemHintSection::RelatedKnowledge], vec![]).unwrap();
        let shared = Arc::new(Shared::default());
        let mut input = turn();
        input.sources.knowledge = true;
        input.conversation.messages = vec![HintMessage {
            role: HintMessageRole::User,
            content: Some("tell me about alice".into()),
        }];
        let operation = operation(composer.clone(), input, shared.clone());
        let mut pending = operation.run().boxed();
        assert!(poll!(&mut pending).is_pending());
        let overlapping = super::composer::operation(composer.clone(), turn(), Arc::default());
        assert!(matches!(
            overlapping.run().await,
            Err(SystemHintError::Busy)
        ));
        let callback = shared.pending.lock().unwrap().take().unwrap();
        operation.cancel();
        assert!(matches!(pending.await, Err(SystemHintError::Cancelled)));
        assert!(!callback.succeed(SystemHintDataResult::Knowledge { snapshot: None }));
        assert!(!shared.cancelled.lock().unwrap().is_empty());
        assert!(
            super::composer::operation(composer, turn(), Arc::default())
                .run()
                .await
                .is_ok()
        );
    });
}

#[test]
fn abandoned_future_cancels_host_work_and_new_operation_can_run() {
    block_on(async {
        let composer =
            SystemHintComposer::new(vec![SystemHintSection::Initiative], vec![]).unwrap();
        let shared = Arc::new(Shared::default());
        let mut input = turn();
        input.sources.initiatives = true;
        input.conversation.chat_id = Some("chat".into());
        let operation = operation(composer.clone(), input, shared.clone());
        let mut pending = operation.run().boxed();
        assert!(poll!(&mut pending).is_pending());
        drop(pending);
        let callback = shared.pending.lock().unwrap().take().unwrap();
        assert!(!callback.succeed(SystemHintDataResult::Initiative { snapshot: None }));
        assert!(!shared.cancelled.lock().unwrap().is_empty());
        assert!(
            super::composer::operation(composer, turn(), Arc::default())
                .run()
                .await
                .is_ok()
        );
        assert!(matches!(
            operation.run().await,
            Err(SystemHintError::AlreadyStarted)
        ));
    });
}

#[test]
fn profiles_share_section_state_and_scope_changes_reset_it() {
    let sections = vec![SystemHintSection::InteractionMode];
    let composer = SystemHintComposer::new(sections.clone(), sections).unwrap();
    block_on(operation(composer.clone(), turn(), Arc::default()).run()).unwrap();
    let mut small = turn();
    small.runtime.profile = SystemHintProfile::Small;
    assert!(
        !block_on(operation(composer.clone(), small, Arc::default()).run())
            .unwrap()
            .unwrap()
            .render()
            .contains("You may use formatting")
    );
    assert!(
        !block_on(operation(composer.clone(), turn(), Arc::default()).run())
            .unwrap()
            .unwrap()
            .render()
            .contains("You may use formatting")
    );
    let mut other = turn();
    other.conversation.scope.agent_id = "other".into();
    assert!(
        block_on(operation(composer, other, Arc::default()).run())
            .unwrap()
            .unwrap()
            .render()
            .contains("You may use formatting")
    );
}
