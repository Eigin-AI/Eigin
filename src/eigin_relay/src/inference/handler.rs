//! POST /v1/chat/completions — the core inference proxy handler.
//!
//! Flow:
//! 1. Validate bearer token and wallet status; per-token rate limiting (per-IP
//!    is applied by the router layer).
//! 2. Parse body minimally: extract `model` (must be in catalog) and `stream` flag.
//!    If streaming, inject `stream_options: {include_usage: true}`.
//!    Never log the body content.
//! 3. Reserve the estimated cost against the balance before forwarding — an atomic
//!    conditional debit that refuses on overdraft, so concurrent requests can't each
//!    draw the same balance.
//! 4. Forward to upstream; stream bytes straight through for SSE, buffer for JSON.
//! 5. While relaying, scan SSE lines for the usage block.
//! 6. After the stream completes, settle by applying `actual − reserved` (charge the
//!    overrun, refund the surplus). A failed forward refunds the reservation in full.

mod stream;

use crate::model_status::{Observation, Outcome, Source, store::now_ms};
use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde_json::Value;

use crate::AppState;
use crate::auth::WalletBearer;
use crate::credits::{CreditLedger, LedgerError, Wallet, WalletStatus};
use crate::error::AppError;
use crate::inference::catalog::ModelConfig;
use crate::inference::estimate;
use crate::inference::rates;
use crate::inference::upstream::UpstreamResponse;
use crate::inference::usage::{self, UsageBlock};

/// Nominal hold applied when a request carries no estimable content (e.g. vision
/// messages). A positive hold means an unestimable request still requires a
/// positive balance to admit, rather than being free.
const NOMINAL_HOLD_MILLICREDITS: i64 = 1;

pub async fn handle(
    State(state): State<Arc<AppState>>,
    WalletBearer(wallet): WalletBearer,
    body: Bytes,
) -> Result<Response, AppError> {
    // Wallet status + per-token rate limiting. Per-IP limiting is handled by the router layer.
    admit(&state, &wallet)?;

    // Parse body to extract `model` and `stream`. Don't log the prompts.
    let (model_config, forwarded_body, estimated_usage) = prepare_body(body, &state)?;

    // Resolve the upstream provider before reserving, so a misconfigured provider
    // fails (503) without holding credits against the balance.
    let provider_id = &model_config.provider;
    let client = state.provider_clients.get(provider_id).ok_or_else(|| {
        AppError::ServiceUnavailable(format!("provider {provider_id} not configured"))
    })?;
    let api_key = state.provider_keys.get(provider_id).ok_or_else(|| {
        AppError::ServiceUnavailable(format!("provider {provider_id} has no key"))
    })?;

    // Reserve the estimated cost before forwarding. This is the concurrency-safe
    // balance gate: concurrent requests can't each draw the same balance, because
    // each hold is an atomic conditional debit that refuses on overdraft.
    let reservation = Reservation::hold(&state, wallet.id, model_config, estimated_usage).await?;

    // Forward to upstream. A failure here sends nothing to the client, so the
    // reservation is refunded in full — we never charge for an unserved request.
    let started = Instant::now();
    let upstream_response = match client
        .chat_completions(forwarded_body, api_key, reservation.model.route.as_deref())
        .await
    {
        Ok(resp) => resp,
        Err(e) => {
            let outcome = match &e {
                AppError::UpstreamStatus(429) => Some(Outcome::Overloaded),
                AppError::UpstreamStatus(status)
                    if *status >= 500 || matches!(*status, 401..=404) =>
                {
                    Some(Outcome::UpstreamFailure)
                }
                AppError::Upstream(_) => Some(Outcome::UpstreamFailure),
                _ => None,
            };
            if let Some(outcome) = outcome {
                state.model_status.record(Observation {
                    model_id: reservation.model.id.clone(),
                    source: Source::Traffic,
                    observed_at_ms: now_ms(),
                    outcome,
                    ttft_ms: None,
                    tps: None,
                });
            }
            reservation.refund().await;
            return Err(e);
        }
    };

    match upstream_response {
        UpstreamResponse::Stream(upstream) => {
            Ok(stream::relay(upstream, started, state, reservation))
        }
        UpstreamResponse::Buffer(bytes) => Ok(relay_buffer(bytes, &state, reservation).await),
    }
}

/// Check that the wallet is active and apply the per-token rate limit. The balance
/// gate is the reservation in [`handle`], not a static floor — a wallet with any
/// positive balance is admitted as long as it can cover the estimated cost.
fn admit(state: &AppState, wallet: &Wallet) -> Result<(), AppError> {
    if wallet.status != WalletStatus::Active {
        return Err(AppError::WalletInactive);
    }
    state.token_rate_limiter.check(wallet.id)?;
    Ok(())
}

/// The millicredits held against the balance before serving a request. Uses the
/// request estimate when available; otherwise a nominal 1 mc so an unestimable
/// request still requires a positive balance to admit.
fn reservation_millicredits(estimated: Option<&UsageBlock>, model: &ModelConfig) -> i64 {
    match estimated {
        Some(u) => rates::compute_cost(u, model),
        None => NOMINAL_HOLD_MILLICREDITS,
    }
}

/// Reserve the estimated cost, mapping an overdraft to a 402.
async fn reserve(
    ledger: &Arc<dyn CreditLedger>,
    wallet_id: uuid::Uuid,
    millicredits: i64,
) -> Result<(), AppError> {
    ledger
        .reserve(wallet_id, millicredits)
        .await
        .map_err(|e| match e {
            LedgerError::InsufficientBalance | LedgerError::NotFound => {
                AppError::InsufficientCredits
            }
            LedgerError::Expired => AppError::WalletExpired,
            LedgerError::Inactive => AppError::WalletInactive,
            other => AppError::Internal(format!("ledger reserve: {other}")),
        })
}

/// Parse the request body, resolve model aliases, look up the model config, and inject
/// `stream_options` if streaming. Returns the resolved model config, the re-serialized
/// body to forward upstream (with model ID rewritten to `upstream_id`), and a usage
/// estimate derived from message lengths.
///
/// Alias resolution: if the client sends an alias, it is silently mapped to the
/// canonical model before lookup. The forwarded body uses the provider's expected
/// `upstream_id`, not the canonical or alias ID.
fn prepare_body(
    body: Bytes,
    state: &AppState,
) -> Result<(ModelConfig, Bytes, Option<UsageBlock>), AppError> {
    let mut json: Value = serde_json::from_slice(&body)
        .map_err(|_| AppError::BadRequest("invalid JSON body".into()))?;

    let request_model_id = json
        .get("model")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::BadRequest("missing 'model' field".into()))?
        .to_owned();

    // Resolve alias -> canonical ID.
    let canonical_id = state
        .alias_map
        .get(&request_model_id)
        .cloned()
        .ok_or_else(|| AppError::BadRequest(format!("unknown model: {request_model_id}")))?;

    let model_config = state
        .canonical_models
        .get(&canonical_id)
        .cloned()
        .ok_or_else(|| AppError::Internal(format!("canonical model missing: {canonical_id}")))?;

    let is_stream = json
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Inject stream_options so the upstream emits a final usage chunk.
    if is_stream {
        json["stream_options"] = serde_json::json!({ "include_usage": true });
    }

    // Rewrite model to upstream_id before forwarding.
    json["model"] = serde_json::Value::String(model_config.upstream_id().to_string());

    let estimated_usage = estimate::estimate_usage(&json);

    let forwarded_body = Bytes::from(
        serde_json::to_vec(&json)
            .map_err(|e| AppError::Internal(format!("body re-serialization: {e}")))?,
    );

    Ok((model_config, forwarded_body, estimated_usage))
}

/// Relay a buffered JSON response and reconcile the reservation synchronously.
async fn relay_buffer(bytes: Bytes, state: &AppState, reservation: Reservation) -> Response {
    let found_usage = usage::extract_from_response_body(&bytes);
    state.model_status.record(Observation {
        model_id: reservation.model.id.clone(),
        source: Source::Traffic,
        observed_at_ms: now_ms(),
        outcome: crate::model_status::measurement::buffered_outcome(&bytes),
        ttft_ms: None,
        tps: None,
    });
    reservation.settle(found_usage, true).await;
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        bytes,
    )
        .into_response()
}

struct Reservation {
    ledger: Arc<dyn CreditLedger>,
    wallet_id: uuid::Uuid,
    model: ModelConfig,
    estimated_usage: Option<UsageBlock>,
    held: i64,
}

impl Reservation {
    async fn hold(
        state: &AppState,
        wallet_id: uuid::Uuid,
        model: ModelConfig,
        estimated_usage: Option<UsageBlock>,
    ) -> Result<Self, AppError> {
        let held = reservation_millicredits(estimated_usage.as_ref(), &model);
        reserve(&state.ledger, wallet_id, held).await?;
        Ok(Self {
            ledger: state.ledger.clone(),
            wallet_id,
            model,
            estimated_usage,
            held,
        })
    }

    /// Use the estimate after delivering output if the exact usage never arrived.
    /// A crash before reconciliation leaves the estimate charged to the wallet (#234).
    async fn settle(self, reported: Option<UsageBlock>, output_shipped: bool) {
        let usage = if output_shipped {
            reported.or(self.estimated_usage)
        } else {
            reported
        };
        let actual = usage.map_or(0, |usage| rates::compute_cost(&usage, &self.model));
        apply_delta(self.ledger, self.wallet_id, actual - self.held).await;
    }

    async fn refund(self) {
        apply_delta(self.ledger, self.wallet_id, -self.held).await;
    }
}

/// Apply a signed balance adjustment (positive charges, negative refunds). No-op on
/// zero. A settle failure is an accepted small-loss risk: the user got their response
/// but we couldn't reconcile the hold, so it stays as the charge.
async fn apply_delta(
    ledger: Arc<dyn CreditLedger>,
    wallet_id: uuid::Uuid,
    delta_millicredits: i64,
) {
    if delta_millicredits == 0 {
        return;
    }
    if let Err(e) = ledger.debit(wallet_id, delta_millicredits).await {
        tracing::error!(
            wallet_id = %wallet_id,
            error = %e,
            delta_millicredits,
            "settlement adjustment failed"
        );
    }
}
