use super::{
    OAuthConfig, OAuthError,
    config::{endpoint, invalid},
};
use std::collections::HashSet;
use url::Url;

/// Build a provider authorization URL with the configured redirect and scopes.
#[uniffi::export]
pub fn oauth_authorization_url(
    config: OAuthConfig,
    challenge: String,
    state: String,
) -> Result<String, OAuthError> {
    let mut url = endpoint(&config.authorization_endpoint)?;
    endpoint(&config.token_endpoint)?;
    let mut params = config.extra_authorization_params;
    let mut add = |name: &str, value: String| {
        if params.insert(name.into(), value).is_some() {
            Err(invalid("Duplicate authorization parameter"))
        } else {
            Ok(())
        }
    };
    add("response_type", "code".into())?;
    add("client_id", config.client_id)?;
    add("redirect_uri", config.redirect_uri)?;
    add("code_challenge", challenge)?;
    add("code_challenge_method", "S256".into())?;
    add("state", state)?;
    if !config.scopes.is_empty() {
        add("scope", config.scopes.join(" "))?;
    }
    let encoded = super::oauth_form(params);
    let combined = match url.query() {
        Some(existing) if !existing.is_empty() => format!("{existing}&{encoded}"),
        _ => encoded,
    };
    let mut names = HashSet::new();
    if url::form_urlencoded::parse(combined.as_bytes()).any(|(name, _)| !names.insert(name)) {
        return Err(invalid("Duplicate authorization parameter"));
    }
    url.set_query(Some(&combined));
    Ok(url.into())
}

/// Extract a code only after checking the callback against the pending state.
#[uniffi::export]
pub fn oauth_callback_code(callback: String, state: String) -> Result<String, OAuthError> {
    let url = Url::parse(&callback).map_err(|_| invalid("Invalid callback URL"))?;
    // URL query items preserve literal plus signs, unlike form bodies.
    let query = url.query().unwrap_or_default().replace('+', "%2B");
    let value = |key: &str| {
        let mut matches = url::form_urlencoded::parse(query.as_bytes()).filter(|(k, _)| k == key);
        let first = matches.next().map(|(_, v)| v.into_owned());
        if matches.next().is_some() {
            return Err(invalid("Ambiguous callback parameters"));
        }
        Ok(first)
    };
    if let Some(reason) = value("error")? {
        return Err(invalid(&reason));
    }
    if value("state")?.as_deref() != Some(&state) {
        return Err(invalid("State mismatch"));
    }
    value("code")?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("No authorization code received"))
}
