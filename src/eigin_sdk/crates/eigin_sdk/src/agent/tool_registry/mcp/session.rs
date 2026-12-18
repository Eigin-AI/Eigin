use super::{McpTool, protocol::Connection};
use crate::agent::tool_registry::PendingHttpRequests;
use crate::http::{HttpOperation, HttpTransport};
use serde_json::Value;
use std::sync::{Arc, Mutex, Weak, atomic::AtomicU64};

/// Discovery or execution failure before a tool result was returned.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum McpError {
    #[error("Invalid server URL")]
    InvalidUrl,
    #[error("Not connected to MCP server")]
    Disconnected,
    #[error("Session expired. Re-authorize in Settings → MCP Servers.")]
    AuthExpired,
    #[error("Session expired. Re-authorize in Settings → MCP Servers.")]
    CredentialsUnavailable,
    #[error("MCP request cancelled")]
    Cancelled,
    #[error("MCP response exceeds the size limit")]
    ResponseTooLarge,
    #[error("MCP request timed out")]
    Timeout,
    #[error("Connection failed: {reason}")]
    Failed { reason: String },
}

#[derive(Default)]
struct State {
    generation: u64,
    connection: Option<Arc<Connection>>,
    pending: Vec<Weak<HttpOperation>>,
}

pub(super) struct Client {
    pub(super) endpoint: String,
    pub(super) namespace: String,
    transport: Arc<dyn HttpTransport>,
    pub(super) can_retry: bool,
    pub(super) next_id: AtomicU64,
    state: Mutex<State>,
}

impl Client {
    pub(super) fn reset(&self, expected: Option<(u64, &Arc<Connection>)>) -> u64 {
        let mut state = self.state.lock().unwrap();
        if let Some((generation, connection)) = expected
            && !state.matches(generation, connection)
        {
            return state.generation;
        }
        state.connection = None;
        state.generation += 1;
        let generation = state.generation;
        let pending = std::mem::take(&mut state.pending);
        drop(state);
        for operation in pending.into_iter().filter_map(|op| op.upgrade()) {
            operation.cancel();
        }
        generation
    }

    pub(super) fn operation(
        &self,
        generation: u64,
        matches_connection: impl FnOnce(Option<&Connection>) -> bool,
    ) -> Result<Arc<HttpOperation>, McpError> {
        let mut state = self.state.lock().unwrap();
        if state.generation != generation || !matches_connection(state.connection.as_deref()) {
            return Err(McpError::Disconnected);
        }
        let operation = HttpOperation::with_transport(self.transport.clone());
        state.pending.retain(|op| op.strong_count() > 0);
        state.pending.push(Arc::downgrade(&operation));
        Ok(operation)
    }
}

impl State {
    fn matches(&self, generation: u64, connection: &Arc<Connection>) -> bool {
        self.generation == generation
            && self
                .connection
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, connection))
    }
}

/// One server and its endpoint-scoped, host-authenticated HTTP adapter.
#[derive(uniffi::Object)]
pub struct McpSession {
    client: Arc<Client>,
}

#[uniffi::export]
impl McpSession {
    /// Allow reconnect only when the adapter can supply a fresh token on initialize.
    #[uniffi::constructor]
    pub fn new(
        endpoint: String,
        namespace: String,
        transport: Box<dyn HttpTransport>,
        can_retry: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            client: Arc::new(Client {
                endpoint,
                namespace,
                transport: transport.into(),
                can_retry,
                next_id: AtomicU64::new(1),
                state: Mutex::default(),
            }),
        })
    }

    /// Replace the previous generation and publish tools only after discovery succeeds.
    pub async fn discover(&self) -> Result<Vec<Arc<McpTool>>, McpError> {
        let generation = self.client.reset(None);
        let connection = Arc::new(
            self.client
                .connect(generation, &PendingHttpRequests::default())
                .await?,
        );
        let tools = connection
            .tools
            .iter()
            .map(|remote| McpTool::bind(self.client.clone(), generation, remote.clone()))
            .collect();
        let mut state = self.client.state.lock().unwrap();
        if state.generation != generation {
            return Err(McpError::Disconnected);
        }
        state.connection = Some(connection);
        Ok(tools)
    }

    /// Server instructions from the last successful handshake.
    pub fn instructions(&self) -> Option<String> {
        self.client
            .state
            .lock()
            .unwrap()
            .connection
            .as_ref()?
            .instructions
            .clone()
    }

    /// Withdraw every binding and abort pending HTTP exchanges.
    pub fn disconnect(&self) {
        self.client.reset(None);
    }
}

impl Client {
    pub(super) fn connection_for(
        &self,
        generation: u64,
        declaration: &Arc<Value>,
    ) -> Result<Arc<Connection>, McpError> {
        let state = self.state.lock().unwrap();
        if state.generation != generation {
            return Err(McpError::Disconnected);
        }
        state
            .connection
            .as_ref()
            .filter(|connection| {
                connection
                    .tools
                    .iter()
                    .any(|tool| Arc::ptr_eq(tool, declaration))
            })
            .cloned()
            .ok_or(McpError::Disconnected)
    }

    pub(super) fn replace_connection(
        &self,
        generation: u64,
        previous: &Arc<Connection>,
        next: Connection,
    ) {
        let mut state = self.state.lock().unwrap();
        if state.matches(generation, previous) {
            state.connection = Some(Arc::new(next));
        }
    }
}
