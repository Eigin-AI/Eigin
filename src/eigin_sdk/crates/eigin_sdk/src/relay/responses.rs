use serde::Deserialize;

/// Wallet spendability reported by the relay.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum RelayWalletStatus {
    Active,
    Refunded,
    Closed,
}

/// Redeemed credit wallet credentials and current balance.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayRedeemResponse {
    pub token: String,
    pub credits: i64,
    pub status: RelayWalletStatus,
}

/// Credit balance response.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayBalanceResponse {
    pub credits: i64,
    pub status: RelayWalletStatus,
}

/// Purchasable credit product.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayCreditProduct {
    pub id: String,
    pub credits: i64,
}

/// Mirrored asset manifest.
#[derive(Clone, Debug, PartialEq, Deserialize, uniffi::Record)]
pub struct RelayAssetManifest {
    pub id: String,
    pub version: String,
    pub files: Vec<RelayAssetFile>,
}

/// File entry in a mirrored asset manifest.
#[derive(Clone, Debug, PartialEq, Deserialize, uniffi::Record)]
pub struct RelayAssetFile {
    pub path: String,
    pub size: i64,
    pub sha256: String,
    pub url: String,
}

#[derive(Deserialize)]
pub(super) struct ProductCatalog {
    pub products: Vec<RelayCreditProduct>,
}
