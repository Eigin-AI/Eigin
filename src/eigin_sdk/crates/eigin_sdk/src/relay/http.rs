use super::RelayApiError;
use crate::http::{HttpOperation, HttpRequest, HttpTransportError};
use serde::de::DeserializeOwned;
use std::sync::Arc;

const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

pub(super) async fn json<T: DeserializeOwned>(
    operation: Arc<HttpOperation>,
    request: HttpRequest,
) -> Result<T, RelayApiError> {
    serde_json::from_slice(&bytes(operation, request).await?).map_err(|_| RelayApiError::Decoding)
}

pub(super) async fn bytes(
    op: Arc<HttpOperation>,
    request: HttpRequest,
) -> Result<Vec<u8>, RelayApiError> {
    let head = op.send(request).await.map_err(network_error)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = op.read().await.map_err(network_error)? {
        if chunk.len() > MAX_RESPONSE_BYTES - bytes.len() {
            op.cancel();
            return Err(RelayApiError::Network {
                reason: "Relay response exceeds 4 MiB".into(),
            });
        }
        bytes.extend(chunk);
    }
    if !(200..300).contains(&head.status) {
        return Err(RelayApiError::from_response(head.status, &bytes));
    }
    Ok(bytes)
}

fn network_error(error: HttpTransportError) -> RelayApiError {
    let reason = match error {
        HttpTransportError::Failed { reason, .. } => reason,
        other => other.to_string(),
    };
    RelayApiError::Network { reason }
}
