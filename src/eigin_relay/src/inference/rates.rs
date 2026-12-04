//! Credit cost computation from upstream usage numbers.
//!
//! Catalog rates set a fixed credit tariff for each token category.
//! Margin and platform cut are applied in IAP tier pricing on the app side.

use crate::inference::catalog::ModelConfig;
use crate::inference::usage::UsageBlock;

/// Compute the cost in millicredits for a completed request.
///
/// Cost = (ordinary input × input rate + cache reads × read rate + cache writes × write rate
///         + output × output rate) / 1,000,000
///
/// Rounded up to a minimum of 1 millicredit.
pub fn compute_cost(usage: &UsageBlock, model: &ModelConfig) -> i64 {
    let reads = usage.cached_tokens.min(usage.prompt_tokens);
    let remaining = usage.prompt_tokens - reads;
    let writes = usage.cache_write_tokens.min(remaining);
    let write_rate = model
        .cache_write_millicredits_per_1m_tokens
        .unwrap_or(model.input_millicredits_per_1m_tokens);
    let parts = [
        (remaining - writes, model.input_millicredits_per_1m_tokens),
        (writes, write_rate),
        (reads, model.cached_input_millicredits_per_1m_tokens),
        (
            usage.completion_tokens,
            model.output_millicredits_per_1m_tokens,
        ),
    ];
    let cost = parts
        .into_iter()
        .map(|(n, rate)| u128::from(n) * u128::from(rate))
        .fold(0u128, u128::saturating_add);
    cost.div_ceil(1_000_000).clamp(1, i64::MAX as u128) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(input: u64, cached: u64, output: u64) -> ModelConfig {
        ModelConfig {
            id: "test-model".into(),
            provider: "default".into(),
            route: None,
            upstream_id: None,
            aliases: vec![],
            input_millicredits_per_1m_tokens: input,
            cache_write_millicredits_per_1m_tokens: None,
            cached_input_millicredits_per_1m_tokens: cached,
            output_millicredits_per_1m_tokens: output,
        }
    }

    fn usage(prompt: u64, cached: u64, completion: u64) -> UsageBlock {
        UsageBlock {
            prompt_tokens: prompt,
            completion_tokens: completion,
            cache_write_tokens: 0,
            cached_tokens: cached,
        }
    }

    #[test]
    fn basic_cost_no_cache() {
        // 1M input, 500k output at 10mc/1M and 20mc/1M
        let m = model(10, 0, 20);
        let u = usage(1_000_000, 0, 500_000);
        // cost = (1_000_000 * 10 + 0 + 500_000 * 20) / 1_000_000 = (10_000_000 + 10_000_000) / 1_000_000 = 20
        assert_eq!(compute_cost(&u, &m), 20);
    }

    #[test]
    fn cache_reduces_cost() {
        // 1M input (500k cached), 500k output at 10/1/20 mc/1M
        let m = model(10, 1, 20);
        let u = usage(1_000_000, 500_000, 500_000);
        // non-cached = 500_000, cached = 500_000
        // cost = (500_000*10 + 500_000*1 + 500_000*20) / 1_000_000
        //      = (5_000_000 + 500_000 + 10_000_000) / 1_000_000 = 15.5 → ceil = 16
        assert_eq!(compute_cost(&u, &m), 16);
    }

    #[test]
    fn minimum_cost_is_one_millicredit() {
        let m = model(0, 0, 0);
        let u = usage(1, 0, 1);
        assert_eq!(compute_cost(&u, &m), 1);
    }

    #[test]
    fn rounds_up_fractional_millicredits() {
        // 1 token at 1mc/1M → rounds up to 1
        let m = model(1, 0, 1);
        let u = usage(1, 0, 1);
        assert_eq!(compute_cost(&u, &m), 1);
    }
}
