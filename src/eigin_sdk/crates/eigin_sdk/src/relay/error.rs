use serde::Deserialize;

/// Classified relay HTTP failure.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error, thiserror::Error)]
pub enum RelayApiError {
    #[error("relay is not configured")]
    NotConfigured,
    #[error("relay response decoding failed")]
    Decoding,
    #[error("relay network error: {reason}")]
    Network { reason: String },
    #[error("authentication failed")]
    Authentication { message: Option<String> },
    #[error("invalid request")]
    InvalidRequest { message: Option<String> },
    #[error("insufficient credits")]
    InsufficientCredits { message: Option<String> },
    #[error("rate limited")]
    RateLimit { message: Option<String> },
    #[error("service unavailable")]
    ServiceUnavailable { message: Option<String> },
    #[error("upstream failure")]
    Upstream { message: Option<String> },
    #[error("proof verification failed")]
    ProofVerificationFailed { message: Option<String> },
    #[error("relay server error ({status})")]
    Server {
        status: u16,
        message: Option<String>,
    },
    #[error("starter offer unavailable")]
    OfferUnavailable,
    #[error("sandbox credit budget exhausted")]
    SandboxBudgetExhausted,
}

#[derive(Deserialize)]
struct Envelope {
    error: Body,
}

#[derive(Deserialize)]
struct Body {
    message: Option<String>,
    #[serde(rename = "type")]
    kind: String,
}

impl RelayApiError {
    /// Classifies a relay response by its error discriminator, then HTTP status.
    pub fn from_response(status: u16, body: &[u8]) -> Self {
        let parsed = serde_json::from_slice::<Envelope>(body).ok();
        let message = parsed.as_ref().and_then(|e| e.error.message.clone());
        match parsed.map(|e| e.error.kind).as_deref() {
            Some("authentication_error") => return Self::Authentication { message },
            Some("invalid_request_error") if status == 422 => {
                return Self::ProofVerificationFailed { message };
            }
            Some("invalid_request_error") => return Self::InvalidRequest { message },
            Some("insufficient_credits") => return Self::InsufficientCredits { message },
            Some("offer_unavailable") if status == 409 => return Self::OfferUnavailable,
            Some("sandbox_budget_exhausted") => return Self::SandboxBudgetExhausted,
            Some("rate_limit_error") => return Self::RateLimit { message },
            Some("service_unavailable") => return Self::ServiceUnavailable { message },
            Some("upstream_error") => return Self::Upstream { message },
            _ => {}
        }
        match status {
            401 => Self::Authentication { message },
            400 => Self::InvalidRequest { message },
            402 => Self::InsufficientCredits { message },
            422 => Self::ProofVerificationFailed { message },
            429 => Self::RateLimit { message },
            502 => Self::Upstream { message },
            503 => Self::ServiceUnavailable { message },
            _ => Self::Server { status, message },
        }
    }
}
