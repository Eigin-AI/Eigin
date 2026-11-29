use super::super::*;
use super::{
    composer::turn,
    operation::{self, Boundary},
};
use futures::{FutureExt, executor::block_on, poll};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

fn guidance_turn() -> SystemHintTurn {
    let mut turn = turn();
    turn.agent.guidance = Some(GuidanceContext {
        bootstrap_complete: true,
        has_spaces: true,
        is_reactive: false,
        proactivity_decided: true,
        capabilities: vec![GuidanceCapability::CoreDocuments],
    });
    turn.conversation.messages = vec![
        HintMessage {
            role: HintMessageRole::Assistant,
            content: Some("Hello".into()),
        },
        HintMessage {
            role: HintMessageRole::User,
            content: Some("Tell me about Alice".into()),
        },
    ];
    turn
}

#[test]
fn guidance_effects_retry_contention_at_most_three_times_before_rendering() {
    for accept in [true, false] {
        let reads = Arc::new(AtomicUsize::new(0));
        let effects = Arc::new(AtomicUsize::new(0));
        let count = reads.clone();
        let mut host = Boundary::new(move |_, request| match request {
            SystemHintDataRequest::GuidanceHistory => {
                count.fetch_add(1, Ordering::SeqCst);
                SystemHintDataResult::GuidanceHistory {
                    entries: Some(vec![]),
                }
            }
            _ => panic!("Unexpected read"),
        });
        let count = effects.clone();
        host.effect = Box::new(move |_, effect| match effect {
            SystemHintEffect::RecordGuidance { expected, delivery } => {
                assert!(expected.is_none());
                assert_eq!(delivery.id, "revisit_core_docs");
                let attempt = count.fetch_add(1, Ordering::SeqCst) + 1;
                SystemHintEffectResult::GuidanceRecorded {
                    accepted: accept && attempt == 3,
                }
            }
        });
        let output = operation::run(
            operation::composer(SystemHintSection::ChatGuidance),
            guidance_turn(),
            host,
        )
        .unwrap();
        assert_eq!(output.is_some(), accept);
        assert_eq!(reads.load(Ordering::SeqCst), 3);
        assert_eq!(effects.load(Ordering::SeqCst), 3);
    }
}

#[derive(Default)]
struct Pending {
    effect: Mutex<Option<Arc<SystemHintEffectCompletion>>>,
    read: Mutex<Option<Arc<SystemHintReadCompletion>>>,
    committed: Mutex<Vec<GuidanceHistoryEntry>>,
    cancelled: Mutex<Vec<u64>>,
}

struct Host {
    pending: Arc<Pending>,
    suspend_effect: bool,
}

impl SystemHintHost for Host {
    fn start_read(
        &self,
        _: u64,
        _: HintScope,
        request: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    ) {
        match request {
            SystemHintDataRequest::GuidanceHistory => {
                completion.succeed(SystemHintDataResult::GuidanceHistory {
                    entries: Some(vec![]),
                });
            }
            SystemHintDataRequest::Knowledge => {
                *self.pending.read.lock().unwrap() = Some(completion);
            }
            _ => panic!("Unexpected read"),
        }
    }

    fn start_effect(
        &self,
        _: u64,
        _: HintScope,
        effect: SystemHintEffect,
        completion: Arc<SystemHintEffectCompletion>,
    ) {
        if self.suspend_effect {
            *self.pending.effect.lock().unwrap() = Some(completion);
        } else {
            let SystemHintEffect::RecordGuidance { delivery, .. } = effect;
            self.pending.committed.lock().unwrap().push(delivery);
            completion.succeed(SystemHintEffectResult::GuidanceRecorded { accepted: true });
        }
    }

    fn cancel_request(&self, id: u64) {
        self.pending.cancelled.lock().unwrap().push(id);
    }
}

#[test]
fn cancellation_rejects_late_effects_and_preserves_already_committed_guidance() {
    block_on(async {
        for suspend_effect in [true, false] {
            let composer = SystemHintComposer::new(
                vec![
                    SystemHintSection::ChatGuidance,
                    SystemHintSection::RelatedKnowledge,
                ],
                vec![],
            )
            .unwrap();
            let pending = Arc::new(Pending::default());
            let mut input = guidance_turn();
            input.sources.knowledge = true;
            let operation = SystemHintOperation::new(
                composer.clone(),
                input,
                Box::new(Host {
                    pending: pending.clone(),
                    suspend_effect,
                }),
            );
            let mut running = operation.run().boxed();
            assert!(poll!(&mut running).is_pending());
            operation.cancel();
            assert!(matches!(running.await, Err(SystemHintError::Cancelled)));
            if suspend_effect {
                assert!(
                    !pending
                        .effect
                        .lock()
                        .unwrap()
                        .take()
                        .unwrap()
                        .succeed(SystemHintEffectResult::GuidanceRecorded { accepted: true })
                );
            } else {
                assert!(
                    !pending
                        .read
                        .lock()
                        .unwrap()
                        .take()
                        .unwrap()
                        .succeed(SystemHintDataResult::Knowledge { snapshot: None })
                );
            }
            assert_eq!(
                pending.committed.lock().unwrap().len(),
                usize::from(!suspend_effect)
            );
            assert!(!pending.cancelled.lock().unwrap().is_empty());
            assert!(
                SystemHintOperation::new(composer, turn(), Box::new(Boundary::disconnected()))
                    .run()
                    .await
                    .unwrap()
                    .is_none()
            );
        }
    });
}
