/// Search terms and optional filters for one Relay search.
#[derive(uniffi::Record)]
pub struct RelaySearchQuery {
    pub query: String,
    pub region: Option<String>,
    pub focus: Option<String>,
}

impl RelaySearchQuery {
    pub(super) fn apply_to(&self, url: &mut url::Url) {
        let mut params = url.query_pairs_mut();
        params.append_pair("q", &self.query);
        if let Some(region) = &self.region {
            params.append_pair("region", region);
        }
        if let Some(focus) = &self.focus {
            params.append_pair("focus", focus);
        }
    }
}

#[derive(serde::Serialize)]
pub(super) struct CreditProof {
    #[serde(rename = "type")]
    pub kind: super::RelayCreditProofType,
    pub proof: String,
}
