//! Error types for the relay service.

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Log severity for an error response, chosen per variant.
#[derive(Clone, Copy)]
enum Severity {
    Error,
    Warn,
    Info,
    Debug,
}

/// Diagnostic detail for an error response, attached as a response extension.
///
/// Read at the return boundary by [`log_errors`] and never serialized into the
/// client-facing body. For server faults `detail` is internal detail we keep out
/// of the response (CASA 6.2.1); it is safe by construction (never an upstream
/// body, which could echo the prompt).
#[derive(Clone)]
struct ErrorLog {
    severity: Severity,
    error_type: &'static str,
    detail: String,
}

/// Logs the error detail of any response carrying an [`ErrorLog`] extension.
///
/// Runs at the return boundary so every `AppError` is logged exactly once, where
/// the response is actually handed back, at the severity its variant sets
/// (client input at Debug, Info, or Warn, server faults at Warn or Error). The detail
/// lives in a response extension, never the body.
pub async fn log_errors(request: Request, next: Next) -> Response {
    let response = next.run(request).await;
    if let Some(log) = response.extensions().get::<ErrorLog>() {
        let status = response.status();
        match log.severity {
            Severity::Error => {
                tracing::error!(%status, error_type = log.error_type, detail = %log.detail, "request error")
            }
            Severity::Warn => {
                tracing::warn!(%status, error_type = log.error_type, detail = %log.detail, "request error")
            }
            Severity::Info => {
                tracing::info!(%status, error_type = log.error_type, detail = %log.detail, "request error")
            }
            Severity::Debug => {
                tracing::debug!(%status, error_type = log.error_type, detail = %log.detail, "request error")
            }
        }
    }
    response
}

/// Application-level errors returned as HTTP responses.
///
/// Each variant maps to a specific HTTP status code and includes
/// a user-facing error message.
#[derive(Debug)]
pub enum AppError {
    /// Missing or invalid authentication key (401).
    Unauthorized,
    /// Malformed request or missing parameters (400).
    BadRequest(String),
    /// Request validation failed — well-formed but semantically invalid (422).
    UnprocessableEntity(String),
    /// Insufficient credits to process the request (402).
    InsufficientCredits,
    /// Starter issuance disabled or lifetime cap reached (409).
    OfferUnavailable,
    /// Wallet admission deadline passed (402).
    WalletExpired,
    /// Wallet closed or refunded (402).
    WalletInactive,
    /// Rate limit exceeded for client IP or token (429).
    RateLimited,
    /// Monthly search quota exhausted (429).
    PoolExhausted,
    /// Requested model asset is not configured on this relay (404).
    AssetNotFound,
    /// Sandbox credit-issuance budget exhausted for the current period (429).
    SandboxBudgetExhausted,
    /// Upstream service unavailable or not configured (503).
    ServiceUnavailable(String),
    /// Upstream search service error (502).
    Upstream(String),
    /// Upstream HTTP rejection, retaining status without response content.
    UpstreamStatus(u16),
    /// Internal server error (500).
    Internal(String),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthorized => write!(f, "unauthorized"),
            Self::BadRequest(msg) => write!(f, "bad request: {msg}"),
            Self::UnprocessableEntity(msg) => write!(f, "unprocessable entity: {msg}"),
            Self::InsufficientCredits => write!(f, "insufficient credits"),
            Self::OfferUnavailable => write!(f, "starter offer unavailable"),
            Self::WalletExpired => write!(f, "wallet expired"),
            Self::WalletInactive => write!(f, "wallet inactive"),
            Self::RateLimited => write!(f, "rate limited"),
            Self::PoolExhausted => write!(f, "pool exhausted"),
            Self::AssetNotFound => write!(f, "asset not found"),
            Self::SandboxBudgetExhausted => write!(f, "sandbox budget exhausted"),
            Self::ServiceUnavailable(msg) => write!(f, "service unavailable: {msg}"),
            Self::UpstreamStatus(status) => write!(f, "upstream status: {status}"),
            Self::Upstream(msg) => write!(f, "upstream error: {msg}"),
            Self::Internal(msg) => write!(f, "internal error: {msg}"),
        }
    }
}

impl std::error::Error for AppError {}

impl AppError {
    fn response_parts(self) -> (StatusCode, String, ErrorLog) {
        match self {
            Self::Unauthorized => public_error(
                StatusCode::UNAUTHORIZED,
                "invalid or missing API key",
                "authentication_error",
                "unauthorized",
                Severity::Debug,
            ),
            Self::BadRequest(message) => public_error(
                StatusCode::BAD_REQUEST,
                message.clone(),
                "invalid_request_error",
                message,
                Severity::Info,
            ),
            // Verification details stay private; Warn keeps repeated failures visible.
            Self::UnprocessableEntity(detail) => public_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "request could not be processed",
                "invalid_request_error",
                detail,
                Severity::Warn,
            ),
            Self::InsufficientCredits => CreditFailure::InsufficientCredits.response_parts(),
            Self::OfferUnavailable => CreditFailure::OfferUnavailable.response_parts(),
            Self::WalletExpired => CreditFailure::WalletExpired.response_parts(),
            Self::WalletInactive => CreditFailure::WalletInactive.response_parts(),
            Self::RateLimited => public_error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate limited — try again shortly",
                "rate_limit_error",
                "rate limited",
                Severity::Debug,
            ),
            Self::PoolExhausted => public_error(
                StatusCode::TOO_MANY_REQUESTS,
                "monthly search quota exhausted",
                "rate_limit_error",
                "pool exhausted",
                Severity::Debug,
            ),
            Self::AssetNotFound => public_error(
                StatusCode::NOT_FOUND,
                "unknown asset",
                "asset_not_found",
                "asset not configured",
                Severity::Debug,
            ),
            Self::SandboxBudgetExhausted => CreditFailure::SandboxBudgetExhausted.response_parts(),
            Self::ServiceUnavailable(detail) => public_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "service temporarily unavailable",
                "service_unavailable",
                detail,
                Severity::Error,
            ),
            Self::UpstreamStatus(status) => upstream_error(format!("upstream status: {status}")),
            Self::Upstream(detail) => upstream_error(detail),
            Self::Internal(detail) => public_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal server error",
                "internal_error",
                detail,
                Severity::Error,
            ),
        }
    }
}

enum CreditFailure {
    SandboxBudgetExhausted,
    InsufficientCredits,
    OfferUnavailable,
    WalletExpired,
    WalletInactive,
}

impl CreditFailure {
    fn response_parts(self) -> (StatusCode, String, ErrorLog) {
        match self {
            CreditFailure::SandboxBudgetExhausted => public_error(
                StatusCode::TOO_MANY_REQUESTS,
                "sandbox credit budget exhausted, try again later",
                "sandbox_budget_exhausted",
                "sandbox budget exhausted",
                Severity::Warn,
            ),
            CreditFailure::InsufficientCredits => public_error(
                StatusCode::PAYMENT_REQUIRED,
                "insufficient credits",
                "insufficient_credits",
                "insufficient credits",
                Severity::Debug,
            ),
            CreditFailure::OfferUnavailable => public_error(
                StatusCode::CONFLICT,
                "starter offer unavailable",
                "offer_unavailable",
                "starter issuance unavailable",
                Severity::Info,
            ),
            CreditFailure::WalletExpired => public_error(
                StatusCode::PAYMENT_REQUIRED,
                "wallet expired",
                "wallet_expired",
                "wallet expired",
                Severity::Info,
            ),
            CreditFailure::WalletInactive => public_error(
                StatusCode::PAYMENT_REQUIRED,
                "wallet inactive",
                "wallet_inactive",
                "wallet inactive",
                Severity::Debug,
            ),
        }
    }
}

fn upstream_error(detail: String) -> (StatusCode, String, ErrorLog) {
    public_error(
        StatusCode::BAD_GATEWAY,
        "upstream service error",
        "upstream_error",
        detail,
        Severity::Warn,
    )
}

fn public_error(
    status: StatusCode,
    message: impl Into<String>,
    error_type: &'static str,
    detail: impl Into<String>,
    severity: Severity,
) -> (StatusCode, String, ErrorLog) {
    (
        status,
        message.into(),
        ErrorLog {
            severity,
            error_type,
            detail: detail.into(),
        },
    )
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message, log) = self.response_parts();
        // Use OpenAI-compatible error format so existing inference clients handle errors correctly.
        let body = axum::Json(json!({
            "error": {
                "message": message,
                "type": log.error_type,
            }
        }));
        // The detail rides along as an extension, logged at the return boundary
        // by `log_errors`, never in the client-facing body.
        let mut response = (status, body).into_response();
        response.extensions_mut().insert(log);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::StatusCode;
    use serde_json::Value;

    async fn extract_json(response: Response) -> Value {
        let body = response.into_body();
        let bytes = to_bytes(body, 1024).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// The internal detail carried for logging, from the response extension.
    fn log_detail(response: &Response) -> String {
        response
            .extensions()
            .get::<ErrorLog>()
            .expect("ErrorLog extension")
            .detail
            .clone()
    }

    /// The log severity carried on the response extension.
    fn log_severity(response: &Response) -> Severity {
        response
            .extensions()
            .get::<ErrorLog>()
            .expect("ErrorLog extension")
            .severity
    }

    #[tokio::test]
    async fn unauthorized_returns_401() {
        let response = AppError::Unauthorized.into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let json = extract_json(response).await;
        assert_eq!(json["error"]["message"], "invalid or missing API key");
    }

    #[tokio::test]
    async fn bad_request_returns_400() {
        let response = AppError::BadRequest("test error".into()).into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json = extract_json(response).await;
        assert_eq!(json["error"]["message"], "test error");
    }

    #[tokio::test]
    async fn unprocessable_entity_returns_opaque_422() {
        let response =
            AppError::UnprocessableEntity("grant verification failed: ExpiredSignature".into())
                .into_response();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        // Detail is kept for logging in the extension, not the body.
        assert_eq!(
            log_detail(&response),
            "grant verification failed: ExpiredSignature"
        );
        // Warn severity so forged-proof probing stays visible under the info filter.
        assert!(matches!(log_severity(&response), Severity::Warn));
        let json = extract_json(response).await;
        assert_eq!(json["error"]["message"], "request could not be processed");
        assert_eq!(json["error"]["type"], "invalid_request_error");
        // The carried detail must never reach the client body.
        assert!(
            !json["error"]["message"]
                .as_str()
                .unwrap()
                .contains("verification")
        );
    }

    #[tokio::test]
    async fn insufficient_credits_returns_402() {
        let response = AppError::InsufficientCredits.into_response();
        assert_eq!(response.status(), StatusCode::PAYMENT_REQUIRED);
        let json = extract_json(response).await;
        assert_eq!(json["error"]["type"], "insufficient_credits");
    }

    #[tokio::test]
    async fn rate_limited_returns_429() {
        let response = AppError::RateLimited.into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        let json = extract_json(response).await;
        assert_eq!(json["error"]["message"], "rate limited — try again shortly");
    }

    #[tokio::test]
    async fn pool_exhausted_returns_429() {
        let response = AppError::PoolExhausted.into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        let json = extract_json(response).await;
        assert_eq!(json["error"]["message"], "monthly search quota exhausted");
    }

    #[tokio::test]
    async fn asset_not_found_returns_404() {
        let response = AppError::AssetNotFound.into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let json = extract_json(response).await;
        assert_eq!(json["error"]["type"], "asset_not_found");
    }

    #[tokio::test]
    async fn sandbox_budget_exhausted_returns_429() {
        let response = AppError::SandboxBudgetExhausted.into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        let json = extract_json(response).await;
        assert_eq!(json["error"]["type"], "sandbox_budget_exhausted");
    }

    #[tokio::test]
    async fn upstream_returns_opaque_502() {
        let response = AppError::Upstream("provider example returned 500".into()).into_response();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        // Detail is kept for logging in the extension, not the body.
        assert_eq!(log_detail(&response), "provider example returned 500");
        let json = extract_json(response).await;
        assert_eq!(json["error"]["message"], "upstream service error");
        assert_eq!(json["error"]["type"], "upstream_error");
        // The carried detail must never reach the client body.
        assert!(
            !json["error"]["message"]
                .as_str()
                .unwrap()
                .contains("provider")
        );
    }

    #[tokio::test]
    async fn server_failures_keep_internal_details_out_of_client_responses() {
        let cases = [
            (
                AppError::Internal("database error: connection refused".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "internal server error",
                "database error: connection refused",
            ),
            (
                AppError::ServiceUnavailable("provider example not configured".into()),
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                "service temporarily unavailable",
                "provider example not configured",
            ),
        ];
        for (error, status, error_type, message, detail) in cases {
            let response = error.into_response();
            assert_eq!(response.status(), status);
            assert_eq!(log_detail(&response), detail);
            let json = extract_json(response).await;
            assert_eq!(json["error"]["message"], message);
            assert_eq!(json["error"]["type"], error_type);
            assert!(!json.to_string().contains(detail));
        }
    }
}
