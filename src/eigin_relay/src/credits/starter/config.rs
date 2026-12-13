//! Operator-owned starter terms and independent lifetime issuance caps.
use crate::credits::{LedgerError, units::whole_credits_to_millicredits};

/// Default starter allowance in millicredits.
pub const DEFAULT_AMOUNT: i64 = 100_000;
/// Default validity from claim, in seconds.
pub const DEFAULT_VALIDITY_SECONDS: i64 = 30 * 86_400;

/// Current terms for new claims and environment-scoped lifetime caps.
#[derive(Clone)]
pub struct StarterConfig {
    pub production_cap: i64,
    pub sandbox_cap: i64,
    /// Allowance per new wallet, in millicredits.
    pub amount: i64,
    /// Immutable spending lifetime assigned when a wallet is issued.
    pub validity_seconds: i64,
}

impl Default for StarterConfig {
    fn default() -> Self {
        Self {
            production_cap: 0,
            sandbox_cap: 0,
            amount: DEFAULT_AMOUNT,
            validity_seconds: DEFAULT_VALIDITY_SECONDS,
        }
    }
}

impl StarterConfig {
    /// Parse budgets in whole credits; zero disables new issuance.
    pub fn from_env_credit_limits(production: &str, sandbox: &str) -> Result<Self, String> {
        Ok(Self {
            production_cap: Self::parse_credit_limit(production)?,
            sandbox_cap: Self::parse_credit_limit(sandbox)?,
            ..Self::default()
        })
    }

    /// Parse environment terms for new claims; persisted wallets retain their original terms.
    pub fn with_env_terms(mut self, credits: &str, days: &str) -> Result<Self, String> {
        self.amount = Self::parse_credit_limit(credits)?;
        if !(1_000..=1_000_000).contains(&self.amount) {
            return Err("starter credits must be 1..1000 whole credits".into());
        }
        let days = days
            .parse::<i64>()
            .ok()
            .filter(|days| (1..=36_500).contains(days))
            .ok_or("starter validity must be 1..36500 whole days")?;
        self.validity_seconds = days * 86_400;
        Ok(self)
    }

    fn parse_credit_limit(value: &str) -> Result<i64, String> {
        value
            .parse::<i64>()
            .ok()
            .filter(|v| *v >= 0)
            .and_then(whole_credits_to_millicredits)
            .ok_or_else(|| "invalid starter credit budget".into())
    }
}

/// The budget and validity applied atomically to a new starter wallet.
#[derive(Clone, Copy)]
pub struct StarterIssuance<'a> {
    pub bundle: &'a str,
    pub cap: i64,
    pub validity_seconds: i64,
}

impl StarterIssuance<'_> {
    pub(super) fn validate(&self, amount: i64) -> Result<(), LedgerError> {
        if amount <= 0 || !(1..=36_500 * 86_400).contains(&self.validity_seconds) {
            return Err(LedgerError::Internal("invalid starter terms".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowance_limits_do_not_restrict_lifetime_caps() {
        for (credits, expected) in [("1", 1_000), ("1000", 1_000_000)] {
            let config = StarterConfig::from_env_credit_limits("100000", "5000")
                .unwrap()
                .with_env_terms(credits, "30")
                .unwrap();
            assert_eq!(config.amount, expected);
            assert_eq!(config.production_cap, 100_000_000);
            assert_eq!(config.sandbox_cap, 5_000_000);
        }
    }

    #[test]
    fn rejects_invalid_terms_and_preserves_disabled_caps() {
        for (credits, days) in [
            ("0", "30"),
            ("-1", "30"),
            ("1.5", "30"),
            ("1001", "30"),
            ("9223372036854776", "30"),
            ("200", "0"),
            ("200", "36501"),
            ("200", "1.5"),
        ] {
            assert!(
                StarterConfig::default()
                    .with_env_terms(credits, days)
                    .is_err()
            );
        }
        let configured = StarterConfig::default().with_env_terms("75", "7").unwrap();
        assert_eq!(configured.amount, 75_000);
        assert_eq!(configured.validity_seconds, 604_800);
        assert_eq!(configured.production_cap, 0);
        assert_eq!(configured.sandbox_cap, 0);
    }
}
