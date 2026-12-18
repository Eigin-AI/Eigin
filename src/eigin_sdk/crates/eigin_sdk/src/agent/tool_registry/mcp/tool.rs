use super::{Client, McpError, content, protocol::Connection, schema};
use crate::{
    agent::tool_registry::PendingHttpRequests,
    inference::{InferenceToolCall, InferenceToolDefinition, local::LocalToolResult},
};
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) struct McpReply {
    pub(crate) result: LocalToolResult,
    pub(crate) session_expired: bool,
}

/// A remote declaration bound to its original server and discovery generation.
#[derive(uniffi::Object)]
pub struct McpTool {
    client: Arc<Client>,
    generation: u64,
    remote: Arc<Value>,
    definition: InferenceToolDefinition,
}

#[uniffi::export]
impl McpTool {
    /// Exact server name used for cached discovery and calls.
    pub fn remote_name(&self) -> String {
        self.remote["name"]
            .as_str()
            .expect("validated tool name")
            .into()
    }

    /// Display title supplied by the server.
    pub fn title(&self) -> Option<String> {
        self.remote["title"]
            .as_str()
            .or_else(|| self.remote["annotations"]["title"].as_str())
            .map(str::to_owned)
    }

    /// Namespaced declaration offered to the model.
    pub fn definition(&self) -> InferenceToolDefinition {
        self.definition.clone()
    }

    /// Whether this exact declaration remains available on the session.
    pub fn is_current(&self) -> bool {
        self.connection().is_ok()
    }
}

impl McpTool {
    pub(super) fn bind(client: Arc<Client>, generation: u64, remote: Arc<Value>) -> Arc<Self> {
        let definition = schema::definition(&client.namespace, &remote);
        Arc::new(Self {
            client,
            generation,
            remote,
            definition,
        })
    }

    fn connection(&self) -> Result<Arc<Connection>, McpError> {
        self.client.connection_for(self.generation, &self.remote)
    }

    async fn reconnect(
        &self,
        previous: &Arc<Connection>,
        scope: &PendingHttpRequests,
    ) -> Result<(), McpError> {
        if !self.client.can_retry {
            self.client.reset(Some((self.generation, previous)));
            return Err(McpError::AuthExpired);
        }
        if !Arc::ptr_eq(&self.connection()?, previous) {
            return Ok(());
        }
        let mut next = self
            .client
            .connect(self.generation, scope)
            .await
            .inspect_err(|error| {
                if !matches!(error, McpError::Cancelled) {
                    self.client.reset(Some((self.generation, previous)));
                }
            })?;
        next.retain_unchanged_handles(previous);
        self.client
            .replace_connection(self.generation, previous, next);
        Ok(())
    }

    async fn invoke(
        &self,
        args: &Value,
        scope: &PendingHttpRequests,
        may_send: impl Fn() -> bool,
    ) -> Result<Value, McpError> {
        let params = json!({"name":self.remote["name"], "arguments":args});
        let connection = self.connection()?;
        if !may_send() {
            return Err(McpError::Disconnected);
        }

        let result = self.client.call(&connection, &params, scope).await;
        if matches!(result, Err(McpError::CredentialsUnavailable)) {
            self.client.reset(Some((self.generation, &connection)));
        }
        if !result.as_ref().is_err_and(McpError::allows_reconnect) || !may_send() {
            return result;
        }

        self.reconnect(&connection, scope).await?;
        let refreshed = self.connection()?;
        if !may_send() {
            return Err(McpError::Disconnected);
        }

        let replay = self.client.call(&refreshed, &params, scope).await;
        if matches!(
            replay,
            Err(McpError::AuthExpired | McpError::CredentialsUnavailable)
        ) {
            self.client.reset(Some((self.generation, &refreshed)));
        }
        replay
    }

    pub(crate) async fn execute(
        &self,
        call: &InferenceToolCall,
        args: &Value,
        scope: &PendingHttpRequests,
        may_send: impl Fn() -> bool + Send + Sync,
    ) -> McpReply {
        let result = self.invoke(args, scope, may_send).await;
        let expired = matches!(
            result,
            Err(McpError::CredentialsUnavailable | McpError::AuthExpired)
        );
        McpReply {
            result: content::render(&call.id, result),
            session_expired: expired,
        }
    }
}

impl McpError {
    fn allows_reconnect(&self) -> bool {
        matches!(self, Self::Failed { .. } | Self::AuthExpired)
    }
}

impl Connection {
    fn retain_unchanged_handles(&mut self, previous: &Connection) {
        // Preserve identity only for continuously advertised, unchanged declarations.
        for tool in &mut self.tools {
            if let Some(original) = previous
                .tools
                .iter()
                .find(|old| old.as_ref() == tool.as_ref())
            {
                *tool = original.clone();
            }
        }
    }
}
