use super::*;
use crate::inference::{
    request_driver::{RequestHost, bindings::platform::HostPlatform},
    routing::RoutingRequest,
};

/// Completes host context preparation with request-scoped platform capabilities.
#[derive(Default, uniffi::Object)]
pub struct TurnPrepareCallback(pub(super) Arc<Completion<PreparedTurnRequest>>);
#[uniffi::export]
impl TurnPrepareCallback {
    /// Returns false when cancellation or a previous completion already won.
    pub fn succeed(
        &self,
        provider_id: String,
        local: bool,
        routing: Option<RoutingRequest>,
        host: Box<dyn RequestHost>,
    ) -> bool {
        self.0.complete(Ok(PreparedTurnRequest {
            provider_id,
            local,
            routing,
            platform: HostPlatform::new(host.into()),
        }))
    }
    pub fn fail(&self, error: RequestError) {
        self.0.complete(Err(error));
    }
}

/// Acknowledges presentation work before the turn proceeds.
#[derive(Default, uniffi::Object)]
pub struct TurnNotifyCallback(pub(super) Arc<Completion<()>>);
#[uniffi::export]
impl TurnNotifyCallback {
    pub fn succeed(&self) -> bool {
        self.0.complete(Ok(()))
    }
}

/// Completes one tool execution; error results remain ordinary transcript results.
#[derive(uniffi::Object)]
pub struct TurnToolCallback {
    pub(super) response: Arc<Completion<ToolExecution>>,
    pub(super) completion: Mutex<Option<ToolCompletion>>,
}
impl TurnToolCallback {
    fn finish(
        &self,
        action: impl FnOnce(ToolCompletion) -> Result<ToolExecution, RequestError>,
    ) -> bool {
        let completion = self.completion.lock().unwrap().take();
        completion.is_some_and(|completion| self.response.complete(action(completion)))
    }
}
#[uniffi::export]
impl TurnToolCallback {
    pub fn succeed(&self, result: LocalToolResult) -> bool {
        self.succeed_with_policy(result, None)
    }

    /// Cancel before dispatch, using the existing cancellation result.
    pub fn reject(&self) -> bool {
        self.finish(|_| Err(InferenceError::Cancelled.into()))
    }

    /// Return the host's synthetic result without assessment.
    pub fn reject_with_result(&self, result: LocalToolResult) -> bool {
        self.finish(|_| Ok(ToolExecution::rejected(result)))
    }

    /// Complete with the declaration from the tool instance that actually ran.
    pub fn succeed_with_policy(
        &self,
        result: LocalToolResult,
        policy: Option<ToolResultPolicy>,
    ) -> bool {
        self.finish(|completion| Ok(completion.complete(result, policy)))
    }
}

/// Completes a permission prompt. None means the UI closed without a decision.
#[derive(Default, uniffi::Object)]
pub struct TurnGrantCallback(pub(super) Arc<Completion<Option<CallGrant>>>);
#[uniffi::export]
impl TurnGrantCallback {
    pub fn succeed(&self, grant: Option<CallGrant>) -> bool {
        self.0.complete(Ok(grant))
    }
}

/// Supplies the next round's executable registry.
#[derive(Default, uniffi::Object)]
pub struct TurnToolsCallback(pub(super) Arc<Completion<Option<Arc<TurnToolRegistry>>>>);
#[uniffi::export]
impl TurnToolsCallback {
    pub fn succeed(&self, tools: Option<Arc<TurnToolRegistry>>) -> bool {
        self.0.complete(Ok(tools))
    }
}

/// Supplies lifecycle facts sampled at a turn-policy boundary.
#[derive(Default, uniffi::Object)]
pub struct TurnSignalsCallback(pub(super) Arc<Completion<TurnSignals>>);
#[uniffi::export]
impl TurnSignalsCallback {
    pub fn succeed(&self, signals: TurnSignals) -> bool {
        self.0.complete(Ok(signals))
    }
}
