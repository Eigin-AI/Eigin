/// Entitlement source accepted by credit checking and redemption.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum RelayCreditProofType {
    /// A signed consumable App Store purchase.
    AppleIap,
    /// A signed app/account entitlement for starter credits.
    AppleAppTransaction,
    /// A relay-issued grant code.
    Grant,
}
