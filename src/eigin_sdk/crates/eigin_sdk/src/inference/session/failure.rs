use super::{
    InferenceError, RequestError, SecretError, inference_model_not_found, routing::RoutingFailure,
};
use crate::host::http::TransportFailureKind;

impl From<SecretError> for InferenceError {
    fn from(error: SecretError) -> Self {
        match error {
            SecretError::Missing | SecretError::WrongProvider => Self::CredentialsUnavailable,
            SecretError::Unavailable => Self::SecureStorageUnavailable,
            SecretError::RefreshUnavailable => Self::CredentialRefreshUnavailable,
        }
    }
}

pub(super) fn retry(error: &InferenceError) -> bool {
    match error {
        InferenceError::SubscriptionUsageUnavailable
        | InferenceError::Http {
            status: 429 | 500..=599,
            ..
        } => true,
        InferenceError::Transport { domain, code, .. } => matches!(
            TransportFailureKind::from_ns_url_error(domain.as_deref(), *code),
            TransportFailureKind::TimedOut | TransportFailureKind::ConnectionLost
        ),
        _ => false,
    }
}

pub(super) fn classify(error: InferenceError, responses: bool) -> RequestError {
    use RoutingFailure::*;
    let failure = match &error {
        InferenceError::Http { status, body }
            if !responses && inference_model_not_found(*status, body.clone()) =>
        {
            ModelNotFound
        }
        InferenceError::Http {
            status: 429 | 500..=599,
            ..
        } if !responses => ProviderOverloaded,
        InferenceError::Transport { domain, code, .. } => {
            match TransportFailureKind::from_ns_url_error(domain.as_deref(), *code) {
                TransportFailureKind::Offline | TransportFailureKind::ConnectionLost => Offline,
                TransportFailureKind::TimedOut => TimedOut,
                TransportFailureKind::CannotConnect | TransportFailureKind::BadResponse => {
                    ProviderOverloaded
                }
                TransportFailureKind::Other => NotTheModelsFault,
            }
        }
        _ => NotTheModelsFault,
    };
    RequestError::Classified { error, failure }
}
