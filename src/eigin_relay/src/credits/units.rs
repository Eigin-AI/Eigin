//! Conversions between public whole credits and ledger millicredits.

const MILLICREDITS_PER_CREDIT: i64 = 1000;

/// Convert whole credits to ledger units, rejecting arithmetic overflow.
pub fn whole_credits_to_millicredits(credits: i64) -> Option<i64> {
    credits.checked_mul(MILLICREDITS_PER_CREDIT)
}

/// Convert ledger units to whole credits, truncating any fractional remainder.
pub fn millicredits_to_whole_credits(millicredits: i64) -> i64 {
    millicredits / MILLICREDITS_PER_CREDIT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_preserve_units_and_reject_overflow() {
        assert_eq!(whole_credits_to_millicredits(75), Some(75_000));
        assert_eq!(whole_credits_to_millicredits(i64::MAX), None);
        assert_eq!(millicredits_to_whole_credits(75_999), 75);
        assert_eq!(millicredits_to_whole_credits(999), 0);
        assert_eq!(millicredits_to_whole_credits(-1_500), -1);
    }
}
