use super::*;

const CONNECTION_RETRY_DELAYS: &[Duration] = &[Duration::from_secs(1), Duration::from_secs(2)];

/// The protocol and endpoint for a stored credential. OAuth endpoints are fixed.
#[derive(Clone, uniffi::Enum)]
pub enum CloudEndpoint {
    OpenAiCompatible { base_url: String },
    Anthropic { base_url: String },
    ChatGpt,
    Infercom,
}

pub(super) enum Backend {
    Cloud {
        services: Arc<ProviderSessionServices>,
        provider_id: String,
        endpoint: CloudEndpoint,
    },
    Local {
        provider: Arc<LocalInferenceProvider>,
        tools: Option<Arc<LocalToolSession>>,
    },
    EiginRelay {
        provider: Arc<EiginRelayProvider>,
    },
}

/// Request input and provider configuration shared across candidates.
/// Credentials and streams are acquired only when a candidate opens.
#[derive(uniffi::Object)]
pub struct PreparedProvider {
    backend: Backend,
    input: InferenceCompletionInput,
}

#[uniffi::export]
impl PreparedProvider {
    /// Prepares an endpoint without opening a connection or reading credentials.
    #[uniffi::constructor]
    pub fn cloud(
        services: Arc<ProviderSessionServices>,
        provider_id: String,
        endpoint: CloudEndpoint,
        input: InferenceCompletionInput,
    ) -> Arc<Self> {
        Self::prepare(
            Backend::Cloud {
                services,
                provider_id,
                endpoint,
            },
            input,
        )
    }

    /// Supplies a native executor and request-scoped inline tools without accessing credentials.
    #[uniffi::constructor]
    pub fn local(
        provider: Arc<LocalInferenceProvider>,
        tools: Option<Arc<LocalToolSession>>,
        input: InferenceCompletionInput,
    ) -> Arc<Self> {
        Self::prepare(Backend::Local { provider, tools }, input)
    }

    /// Shares the host wallet source for Eigin Relay across attempts.
    #[uniffi::constructor]
    pub fn relay(
        services: Arc<ProviderSessionServices>,
        config: EiginRelayProviderConfig,
        wallets: Box<dyn EiginRelayWalletSource>,
        input: InferenceCompletionInput,
    ) -> Result<Arc<Self>, InferenceError> {
        let provider = EiginRelayProvider::with_shared_transport(
            config,
            Box::new(wallets::RequestWallets::new(wallets)),
            services.transport.clone(),
        )?;
        Ok(Self::prepare(Backend::EiginRelay { provider }, input))
    }

    /// Opens one model with the same credential and connection policy as routed requests.
    pub async fn start_session(
        &self,
        model: String,
        effort: Option<CatalogReasoningEffort>,
    ) -> Result<Arc<ProviderSession>, InferenceError> {
        let mut delays = self.backend.retry_delays().iter();

        loop {
            let input = self
                .backend
                .candidate_input(&self.input, model.clone(), effort);
            let session = self.backend.create_session(input).await?;

            let Err(error) = session.open().await else {
                return Ok(session);
            };

            let Some(delay) = delays.next().filter(|_| failure::retry(&error)) else {
                return Err(session.handle_credential_rejection(error));
            };

            session.wait_for_retry(*delay).await?;
        }
    }
}

impl PreparedProvider {
    fn prepare(backend: Backend, input: InferenceCompletionInput) -> Arc<Self> {
        Arc::new(Self { backend, input })
    }

    pub(crate) async fn candidate(
        &self,
        model: String,
        effort: Option<CatalogReasoningEffort>,
    ) -> Result<Arc<dyn RequestCandidate>, RequestError> {
        let session = self
            .start_session(model, effort)
            .await
            .map_err(|e| failure::classify(e, self.backend.uses_responses()))?;
        Ok(session)
    }
}

impl Backend {
    pub(super) fn uses_responses(&self) -> bool {
        matches!(
            self,
            Self::Cloud {
                endpoint: CloudEndpoint::ChatGpt,
                ..
            }
        )
    }

    fn retry_delays(&self) -> &'static [Duration] {
        match self {
            Self::Local { .. } => &[],
            Self::Cloud { .. } | Self::EiginRelay { .. } => CONNECTION_RETRY_DELAYS,
        }
    }
}
