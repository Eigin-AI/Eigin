//! One active permission decision. Waiters recheck grants after the prompt settles.
use futures_channel::oneshot;
use futures_util::future::{FutureExt, Shared};
use std::sync::Mutex;

#[derive(Default)]
pub(in crate::agent::chat_turn) struct ApprovalQueue {
    pending: Mutex<Option<Shared<oneshot::Receiver<()>>>>,
}

pub(in crate::agent::chat_turn) struct ApprovalSlot<'a> {
    queue: &'a ApprovalQueue,
    _release: oneshot::Sender<()>,
}

impl ApprovalQueue {
    pub(in crate::agent::chat_turn) async fn acquire(&self) -> ApprovalSlot<'_> {
        loop {
            let wait = {
                let mut pending = self.pending.lock().unwrap();
                if let Some(wait) = pending.as_ref() {
                    wait.clone()
                } else {
                    let (send, receive) = oneshot::channel();
                    *pending = Some(receive.shared());
                    return ApprovalSlot {
                        queue: self,
                        _release: send,
                    };
                }
            };
            let _ = wait.await;
        }
    }
}

impl Drop for ApprovalSlot<'_> {
    fn drop(&mut self) {
        // Dropping the sender after releasing this lock wakes every pending caller.
        self.queue.pending.lock().unwrap().take();
    }
}
