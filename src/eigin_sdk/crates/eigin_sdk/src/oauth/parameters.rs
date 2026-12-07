use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use std::collections::HashMap;

/// RFC 3986 unreserved characters are safe in both OAuth query items and token forms.
const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Encode OAuth form parameters, escaping spaces and literal plus separately.
#[uniffi::export]
pub fn oauth_form(params: HashMap<String, String>) -> String {
    let encode = |s: &str| utf8_percent_encode(s, ESCAPE).to_string();
    params
        .into_iter()
        .map(|(k, v)| format!("{}={}", encode(&k), encode(&v)))
        .collect::<Vec<_>>()
        .join("&")
}
