use super::{
    RelayApiError, RelayAssetManifest, RelayBalanceResponse, RelayCreditProduct,
    RelayCreditProofType, RelayModelStatusResponse, RelayRedeemResponse, RelaySearchQuery, http,
    requests::CreditProof, responses::ProductCatalog,
};
use crate::http::{HttpOperation, HttpRequest};
use std::{collections::HashMap, sync::Arc};
use url::Url;

/// Authenticated Relay API client. Each call uses a separate cancellable request.
#[derive(uniffi::Object)]
pub struct RelayApiClient {
    base_url: Url,
    api_key: String,
}

#[uniffi::export]
impl RelayApiClient {
    /// Require HTTPS except for literal loopback addresses on local development servers.
    #[uniffi::constructor]
    pub fn new(base_url: String, api_key: String) -> Result<Arc<Self>, RelayApiError> {
        if api_key.trim().is_empty() {
            return Err(RelayApiError::NotConfigured);
        }
        let base = url::Url::parse(&base_url)
            .ok()
            .filter(|url| match url.scheme() {
                "https" => true,
                "http" => literal_loopback(url, &base_url),
                _ => false,
            })
            .filter(|url| url.host().is_some())
            .filter(|url| url.query().is_none() && url.fragment().is_none())
            .ok_or(RelayApiError::NotConfigured)?;
        Ok(Arc::new(Self {
            base_url: base,
            api_key,
        }))
    }

    /// Read shared model health observations.
    pub async fn model_status(
        &self,
        operation: Arc<HttpOperation>,
    ) -> Result<RelayModelStatusResponse, RelayApiError> {
        http::json(
            operation,
            self.request("GET", self.endpoint(&["models", "status"])),
        )
        .await
    }

    /// Get raw search results with optional regional and site filters.
    pub async fn search(
        &self,
        operation: Arc<HttpOperation>,
        query: RelaySearchQuery,
    ) -> Result<String, RelayApiError> {
        let mut url = self.endpoint(&["search"]);
        query.apply_to(&mut url);
        let bytes = http::bytes(operation, self.request("GET", url)).await?;
        Ok(String::from_utf8(bytes).unwrap_or_default())
    }

    /// List credit products before a wallet exists.
    pub async fn products(
        &self,
        operation: Arc<HttpOperation>,
    ) -> Result<Vec<RelayCreditProduct>, RelayApiError> {
        let catalog: ProductCatalog = http::json(
            operation,
            self.request("GET", self.endpoint(&["credits", "products"])),
        )
        .await?;
        Ok(catalog.products)
    }

    /// Exchange an entitlement proof for a wallet.
    pub async fn redeem(
        &self,
        operation: Arc<HttpOperation>,
        kind: RelayCreditProofType,
        proof: String,
    ) -> Result<RelayRedeemResponse, RelayApiError> {
        let request = self.credit_request("redeem", CreditProof { kind, proof });
        http::json(operation, request).await
    }

    /// Check any entitlement without issuing credits or reserving budget.
    pub async fn check_credits(
        &self,
        operation: Arc<HttpOperation>,
        kind: RelayCreditProofType,
        proof: String,
    ) -> Result<super::RelayCreditCheck, RelayApiError> {
        let request = self.credit_request("check", CreditProof { kind, proof });
        http::json(operation, request).await
    }

    /// Read the balance of a single wallet.
    pub async fn balance(
        &self,
        operation: Arc<HttpOperation>,
        token: String,
    ) -> Result<RelayBalanceResponse, RelayApiError> {
        let mut request = self.request("GET", self.endpoint(&["credits", "balance"]));
        request
            .headers
            .insert("Authorization".into(), format!("Bearer {token}"));
        http::json(operation, request).await
    }

    /// Fetch the versioned download manifest for a model asset.
    pub async fn asset(
        &self,
        operation: Arc<HttpOperation>,
        id: String,
    ) -> Result<RelayAssetManifest, RelayApiError> {
        if matches!(id.as_str(), "" | "." | "..") {
            return Err(RelayApiError::InvalidRequest {
                message: Some("Invalid asset ID".into()),
            });
        }
        http::json(
            operation,
            self.request("GET", self.endpoint(&["assets", &id])),
        )
        .await
    }
}

fn literal_loopback(url: &Url, input: &str) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        // URL parsing normalizes shorthand hosts like 127.1. Require dotted decimal.
        Some(url::Host::Ipv4(ip)) => {
            let host = input
                .split_once("://")
                .and_then(|(_, rest)| rest.split([':', '/']).next());
            ip.is_loopback() && host == url.host_str()
        }
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    }
}

impl RelayApiClient {
    fn credit_request(&self, action: &str, proof: CreditProof) -> HttpRequest {
        let mut request = self.request("POST", self.endpoint(&["credits", action]));
        request
            .headers
            .insert("Content-Type".into(), "application/json".into());
        request.body = serde_json::to_vec(&proof).expect("strings serialize to JSON");
        request
    }

    fn endpoint(&self, segments: &[&str]) -> Url {
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .expect("HTTP(S) URLs have path segments")
            .pop_if_empty()
            .push("v1")
            .extend(segments);
        url
    }

    fn request(&self, method: &str, url: Url) -> HttpRequest {
        HttpRequest {
            method: method.into(),
            url: url.into(),
            headers: HashMap::from([("X-Eigin-Key".into(), self.api_key.clone())]),
            body: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plaintext_relay_requires_a_literal_loopback_address() {
        for base in [
            "http://127.0.0.1:8080/prefix",
            "http://[::1]:8000",
            "http://127.0.0.2",
        ] {
            assert!(
                RelayApiClient::new(base.into(), "test".into()).is_ok(),
                "{base}"
            );
        }
        for base in [
            "http://localhost",
            "http://127.1",
            "http://2130706433",
            "http://127.0.0.1.example.org",
            "http://127.0.0.1@relay.test",
            "http:relay.test/path://127.0.0.1",
            "http://192.168.1.1",
            "http://[::]",
            "ftp://127.0.0.1",
            "http://127.0.0.1/?q=test",
            "http://[::1]/#fragment",
        ] {
            assert!(
                matches!(
                    RelayApiClient::new(base.into(), "test".into()),
                    Err(RelayApiError::NotConfigured)
                ),
                "{base}"
            );
        }
    }
}
