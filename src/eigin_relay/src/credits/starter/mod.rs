//! Apple-backed starter credits and atomic lifetime issuance.

mod config;
mod entitlement;
mod memory;
mod postgres;

pub use config::{DEFAULT_AMOUNT, DEFAULT_VALIDITY_SECONDS, StarterConfig, StarterIssuance};
pub use entitlement::{check, redeem};
