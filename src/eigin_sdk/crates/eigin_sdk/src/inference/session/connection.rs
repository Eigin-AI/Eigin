use super::*;

impl Backend {
    pub(super) async fn create_session(
        &self,
        input: InferenceCompletionInput,
    ) -> Result<Arc<ProviderSession>, InferenceError> {
        let (stream, credential): (Arc<dyn ProviderStream>, _) = match self {
            Self::Local { provider, tools } => (provider.stream(input, tools.clone()), None),
            Self::EiginRelay { provider } => (provider.stream(input)?, None),
            Self::Cloud {
                services,
                provider_id,
                endpoint,
            } => {
                let (stream, lease) = endpoint.connect(services, provider_id, input).await?;
                (stream, Some(lease))
            }
        };

        Ok(ProviderSession::new(
            stream,
            credential,
            self.uses_responses(),
        ))
    }
}

impl CloudEndpoint {
    async fn connect(
        &self,
        services: &Arc<ProviderSessionServices>,
        provider_id: &str,
        input: InferenceCompletionInput,
    ) -> Result<(Arc<dyn ProviderStream>, CredentialLease), InferenceError> {
        let (base_url, kind) = self.destination();
        let lease = services
            .resolve_credential(provider_id.to_owned(), kind)
            .await?;

        let config = InferenceProviderConfig {
            base_url: base_url.into(),
            api_token: lease.token.clone(),
            extra_headers: Default::default(),
        };
        let stream = self.stream(config, services.transport.clone(), input)?;

        lease.check()?;
        Ok((stream, lease))
    }

    fn destination(&self) -> (&str, CredentialKind) {
        match self {
            Self::OpenAiCompatible { base_url } | Self::Anthropic { base_url } => {
                (base_url, CredentialKind::ApiKey)
            }
            Self::ChatGpt => (CHAT_GPT_API, CredentialKind::ChatGpt),
            Self::Infercom => (INFERCOM_API, CredentialKind::Infercom),
        }
    }

    fn stream(
        &self,
        config: InferenceProviderConfig,
        transport: Arc<dyn http::HttpTransport>,
        input: InferenceCompletionInput,
    ) -> Result<Arc<dyn ProviderStream>, InferenceError> {
        Ok(match self {
            Self::Anthropic { .. } => {
                AnthropicProvider::with_shared_transport(config, transport).stream(input)?
            }
            Self::ChatGpt => {
                OpenAiResponsesProvider::with_shared_transport(config, transport).stream(input)?
            }
            Self::OpenAiCompatible { .. } | Self::Infercom => {
                OpenAiCompatibleProvider::with_shared_transport(config, transport).stream(input)?
            }
        })
    }
}
