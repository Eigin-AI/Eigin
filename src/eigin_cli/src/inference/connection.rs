use clap::{Args, ValueEnum};
use eigin_sdk::inference::*;
use std::{
    io,
    sync::{Arc, Mutex},
};

type Error = Box<dyn std::error::Error>;

#[derive(Clone, Copy, ValueEnum)]
enum ProviderKind {
    #[value(name = "openai-compatible")]
    OpenAiCompatible,
    #[value(name = "openai-responses")]
    OpenAiResponses,
    EiginRelay,
    Anthropic,
}

#[derive(Args)]
pub(crate) struct Connection {
    /// Versioned provider endpoint, or relay root URL.
    #[arg(long)]
    base_url: String,
    #[arg(long, value_enum, default_value = "openai-compatible")]
    provider: ProviderKind,
    /// Read credentials from this environment variable, never from arguments.
    #[arg(long, conflicts_with = "no_auth")]
    api_key_env: Option<String>,
    /// Connect to a provider endpoint without an API key.
    #[arg(long)]
    no_auth: bool,
    /// Read the relay application key from this environment variable.
    #[arg(long)]
    relay_key_env: Option<String>,
    /// Read a wallet token from this variable. Repeat in spending order.
    #[arg(long)]
    credit_token_env: Vec<String>,
}

impl Connection {
    pub(super) fn relay_config(&self, chat: bool) -> Result<EiginRelayProviderConfig, Error> {
        if !matches!(self.provider, ProviderKind::EiginRelay) {
            return Err(invalid("web_search requires --provider eigin-relay"));
        }
        if self.api_key_env.is_some() || self.no_auth {
            return Err(invalid(
                "EiginRelay uses --relay-key-env and --credit-token-env, not --api-key-env or --no-auth",
            ));
        }
        let key = self
            .relay_key_env
            .as_deref()
            .ok_or_else(|| invalid("EiginRelay requires --relay-key-env NAME"))?;
        if chat && self.credit_token_env.is_empty() {
            return Err(invalid("EiginRelay chat requires --credit-token-env NAME"));
        }
        Ok(EiginRelayProviderConfig {
            base_url: self.base_url.clone(),
            relay_key: secret(key)?,
        })
    }

    pub(super) fn provider(self, chat: bool) -> Result<Provider, Error> {
        match self.provider {
            ProviderKind::OpenAiCompatible
            | ProviderKind::OpenAiResponses
            | ProviderKind::Anthropic => {
                if self.relay_key_env.is_some() || !self.credit_token_env.is_empty() {
                    return Err(invalid(
                        "EiginRelay credentials require --provider eigin-relay",
                    ));
                }
                let api_token = match self.api_key_env {
                    Some(name) => secret(&name)?,
                    None if self.no_auth => String::new(),
                    None => return Err(invalid("Choose --api-key-env NAME or --no-auth")),
                };
                let config = InferenceProviderConfig {
                    base_url: self.base_url,
                    api_token,
                    extra_headers: Default::default(),
                };
                Ok(match self.provider {
                    ProviderKind::OpenAiResponses => {
                        Provider::OpenAiResponses(OpenAiResponsesProvider::new(config)?)
                    }
                    ProviderKind::Anthropic => Provider::Anthropic(AnthropicProvider::new(config)?),
                    _ => Provider::OpenAiCompatible(OpenAiCompatibleProvider::new(config)?),
                })
            }
            ProviderKind::EiginRelay => {
                let config = self.relay_config(chat)?;
                let tokens = self
                    .credit_token_env
                    .iter()
                    .map(|name| secret(name))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Provider::EiginRelay(EiginRelayProvider::new(
                    config,
                    Box::new(Wallets(Mutex::new(tokens))),
                )?))
            }
        }
    }
}

fn invalid(message: &str) -> Error {
    io::Error::new(io::ErrorKind::InvalidInput, message).into()
}
fn secret(name: &str) -> Result<String, Error> {
    let value = std::env::var(name).map_err(|_| {
        invalid(&format!(
            "Environment variable {name} is missing or is not valid Unicode"
        ))
    })?;
    if value.trim().is_empty() {
        return Err(invalid(&format!("Environment variable {name} is empty")));
    }
    Ok(value)
}

struct Wallets(Mutex<Vec<String>>);
impl EiginRelayWalletSource for Wallets {
    fn next_token(&self, excluded: Vec<String>) -> Result<Option<String>, EiginRelayWalletError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|t| !excluded.contains(t))
            .cloned())
    }
    fn wallet_rejected(
        &self,
        token: String,
        reason: EiginRelayWalletRejection,
    ) -> Result<(), EiginRelayWalletError> {
        if reason != EiginRelayWalletRejection::InsufficientFunds {
            self.0.lock().unwrap().retain(|t| t != &token);
        }
        Ok(())
    }
}

pub(super) enum Provider {
    OpenAiCompatible(Arc<OpenAiCompatibleProvider>),
    OpenAiResponses(Arc<OpenAiResponsesProvider>),
    Anthropic(Arc<AnthropicProvider>),
    EiginRelay(Arc<EiginRelayProvider>),
}
impl Provider {
    pub(super) fn discovery(&self) -> Discovery {
        match self {
            Self::OpenAiCompatible(p) => Discovery::Compatible(p.discovery()),
            Self::OpenAiResponses(p) => Discovery::Responses(p.discovery()),
            Self::Anthropic(p) => Discovery::Anthropic(p.discovery()),
            Self::EiginRelay(p) => Discovery::Compatible(p.discovery()),
        }
    }
    pub(super) fn stream(&self, input: InferenceCompletionInput) -> Result<Stream, InferenceError> {
        match self {
            Self::OpenAiCompatible(p) => Ok(Stream::OpenAiCompatible(p.stream(input)?)),
            Self::OpenAiResponses(p) => Ok(Stream::OpenAiResponses(p.stream(input)?)),
            Self::Anthropic(p) => Ok(Stream::Anthropic(p.stream(input)?)),
            Self::EiginRelay(p) => Ok(Stream::EiginRelay(p.stream(input)?)),
        }
    }
}

#[derive(Clone)]
pub(super) enum Stream {
    OpenAiCompatible(Arc<OpenAiCompatibleStream>),
    OpenAiResponses(Arc<OpenAiResponsesStream>),
    Anthropic(Arc<AnthropicStream>),
    EiginRelay(Arc<EiginRelayStream>),
}
impl Stream {
    pub(super) fn cancel(&self) {
        match self {
            Self::OpenAiCompatible(s) => s.cancel(),
            Self::OpenAiResponses(s) => s.cancel(),
            Self::Anthropic(s) => s.cancel(),
            Self::EiginRelay(s) => s.cancel(),
        }
    }
    pub(super) async fn next(&self) -> Result<Option<InferenceEvent>, InferenceError> {
        match self {
            Self::OpenAiCompatible(s) => s.next().await,
            Self::OpenAiResponses(s) => s.next().await,
            Self::Anthropic(s) => s.next().await,
            Self::EiginRelay(s) => s.next().await,
        }
    }
}

#[derive(Clone)]
pub(super) enum Discovery {
    Compatible(Arc<ModelDiscoveryOperation>),
    Responses(Arc<OpenAiResponsesModelDiscovery>),
    Anthropic(Arc<AnthropicModelDiscovery>),
}
impl Discovery {
    pub(super) fn cancel(&self) {
        match self {
            Self::Compatible(op) => op.cancel(),
            Self::Responses(op) => op.cancel(),
            Self::Anthropic(op) => op.cancel(),
        }
    }
    pub(super) async fn fetch_models(&self) -> Result<Vec<String>, InferenceError> {
        match self {
            Self::Compatible(op) => op.fetch_models().await,
            Self::Responses(op) => op.fetch_models().await,
            Self::Anthropic(op) => op.fetch_models().await,
        }
    }
}
