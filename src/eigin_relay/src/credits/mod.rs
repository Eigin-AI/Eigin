//! Credit system: token generation, ledger trait, implementations, and HTTP handlers.

pub mod apple;
pub mod balance;
pub mod check;
pub mod grant;
pub mod ledger;
pub mod memory;
pub mod postgres;
pub mod products;
mod proof;
pub mod redeem;
pub mod starter;
pub mod token;
pub mod units;

pub use grant::{GrantVerifier, VerifiedGrant};
pub use ledger::{CreditLedger, LedgerError, NewWallet, Wallet, WalletOrigin, WalletStatus};
pub use memory::InMemoryLedger;
pub use postgres::PostgresLedger;
