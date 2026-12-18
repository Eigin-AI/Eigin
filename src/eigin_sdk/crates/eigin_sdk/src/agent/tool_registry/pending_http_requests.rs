use crate::http::HttpOperation;
use std::sync::{Arc, Mutex, Weak};

/// Tracks in-flight HTTP requests so revoking this registry cancels them together.
/// Other turns can keep using the same MCP session.
#[derive(Default)]
pub(crate) struct PendingHttpRequests(Mutex<Pending>);

#[derive(Default)]
struct Pending {
    revoked: bool,
    operations: Vec<Weak<HttpOperation>>,
}

impl PendingHttpRequests {
    pub(crate) fn track(&self, operation: &Arc<HttpOperation>) -> bool {
        let mut pending = self.0.lock().unwrap();
        if pending.revoked {
            return false;
        }
        pending.operations.retain(|op| op.strong_count() > 0);
        pending.operations.push(Arc::downgrade(operation));
        true
    }

    pub(super) fn cancel_all(&self) {
        let operations = {
            let mut pending = self.0.lock().unwrap();
            pending.revoked = true;
            std::mem::take(&mut pending.operations)
        };
        for operation in operations.into_iter().filter_map(|op| op.upgrade()) {
            operation.cancel();
        }
    }
}
