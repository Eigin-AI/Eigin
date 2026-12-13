use serde::Deserialize;
use std::time::SystemTime;

/// Wallet spendability reported by the relay.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum RelayWalletStatus {
    Active,
    Refunded,
    Closed,
    Expired,
}

/// Redeemed credit wallet credentials and current balance.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayRedeemResponse {
    pub token: String,
    pub credits: i64,
    pub status: RelayWalletStatus,
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "super::timestamps::deserialize_optional")]
    pub expires_at: Option<SystemTime>,
    #[serde(default, deserialize_with = "super::timestamps::deserialize_optional")]
    pub server_time: Option<SystemTime>,
}

/// Credit balance response.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayBalanceResponse {
    pub credits: i64,
    pub status: RelayWalletStatus,
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "super::timestamps::deserialize_optional")]
    pub expires_at: Option<SystemTime>,
    #[serde(default, deserialize_with = "super::timestamps::deserialize_optional")]
    pub server_time: Option<SystemTime>,
}

/// Server-owned offer returned without issuing credit.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayCreditOffer {
    pub credits: i64,
    pub validity_seconds: Option<i64>,
}

/// Why a new wallet cannot currently be issued.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayCreditUnavailable {
    pub reason: String,
}

/// Advisory credit eligibility or recovery of an existing wallet.
#[derive(Clone, Debug, Deserialize, uniffi::Enum)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RelayCreditCheck {
    Available {
        available: RelayCreditOffer,
        #[serde(deserialize_with = "super::timestamps::deserialize")]
        server_time: SystemTime,
    },
    Wallet {
        wallet: RelayRedeemResponse,
        #[serde(deserialize_with = "super::timestamps::deserialize")]
        server_time: SystemTime,
    },
    Unavailable {
        unavailable: RelayCreditUnavailable,
        #[serde(deserialize_with = "super::timestamps::deserialize")]
        server_time: SystemTime,
    },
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
