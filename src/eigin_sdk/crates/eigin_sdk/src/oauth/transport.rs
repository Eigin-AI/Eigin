use super::{OAuthError, config::endpoint, oauth_form};
use crate::http::{HttpOperation, HttpRequest};
use std::collections::HashMap;

fn failure(reason: impl ToString) -> OAuthError {
    OAuthError::Token {
        reason: reason.to_string(),
    }
}

/// Send an OAuth form and return the bounded response body on success.
pub(super) async fn post(
    url: &str,
    params: HashMap<String, String>,
    op: &HttpOperation,
) -> Result<Vec<u8>, OAuthError> {
    let head = op
        .send(HttpRequest {
            url: endpoint(url)?.into(),
            method: "POST".into(),
            headers: HashMap::from([(
                "Content-Type".into(),
                "application/x-www-form-urlencoded".into(),
            )]),
            body: oauth_form(params).into_bytes(),
        })
        .await
        .map_err(failure)?;
    let body = read_body(op).await?;
    if !(200..300).contains(&head.status) {
        return Err(status_error(head.status, &body));
    }
    Ok(body)
}

fn status_error(status: u16, body: &[u8]) -> OAuthError {
    if !(400..500).contains(&status) {
        return failure(format!("HTTP {status}"));
    }
    let message = String::from_utf8_lossy(body);
    if message.contains("invalid_grant") || message.contains("unauthorized_client") {
        return OAuthError::RejectedGrant { status };
    }
    failure(format!("HTTP {status}"))
}

async fn read_body(op: &HttpOperation) -> Result<Vec<u8>, OAuthError> {
    const MAX_RESPONSE: usize = 4 * 1024 * 1024;
    let mut body = Vec::new();
    while let Some(chunk) = op.read().await.map_err(failure)? {
        if chunk.len() > MAX_RESPONSE - body.len() {
            op.cancel();
            return Err(failure("Token response exceeds size limit"));
        }
        body.extend(chunk);
    }
    Ok(body)
}
