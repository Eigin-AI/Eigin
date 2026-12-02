use super::{
    key,
    scoring_observations::{RankingObservation, SpeedEstimates},
    types::RoutingOutcome,
};
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
struct Measurements {
    latency: VecDeque<(f64, f64)>,
    throughput: VecDeque<(f64, f64)>,
}

/// Bounded successful measurements, isolated by provider, model, and metric.
#[derive(Default)]
pub(super) struct SpeedHistory {
    samples: HashMap<(String, String), Measurements>,
}

impl SpeedHistory {
    pub fn record(&mut self, outcome: &RoutingOutcome, now: f64) {
        if !now.is_finite() {
            return;
        }
        self.samples.retain(|_, values| {
            for metric in [&mut values.latency, &mut values.throughput] {
                metric.retain(|(time, _)| *time <= now && now - time < 300.);
            }
            !values.latency.is_empty() || !values.throughput.is_empty()
        });
        let values = self
            .samples
            .entry((key(&outcome.provider_id), key(&outcome.model)))
            .or_default();
        for (metric, value) in [
            (
                &mut values.latency,
                outcome
                    .first_token_seconds
                    .filter(|v| v.is_finite() && *v >= 0.),
            ),
            (
                &mut values.throughput,
                outcome
                    .tokens_per_second
                    .filter(|v| v.is_finite() && *v > 0.),
            ),
        ] {
            if let Some(value) = value {
                metric.push_back((now, value));
                while metric.len() > 4 {
                    metric.pop_front();
                }
            }
        }
    }

    pub fn estimates(&self, provider: &str, model: &str, now: f64) -> SpeedEstimates {
        let Some(values) = self.samples.get(&(key(provider), key(model))) else {
            return SpeedEstimates::default();
        };
        SpeedEstimates {
            latency: estimate(&values.latency, now),
            throughput: estimate(&values.throughput, now),
        }
    }
}

fn estimate(values: &VecDeque<(f64, f64)>, now: f64) -> Option<RankingObservation> {
    let mut valid: Vec<_> = values
        .iter()
        .copied()
        .filter(|(time, _)| *time <= now && now - time < 300.)
        .collect();
    if valid.len() < 3 {
        return None;
    }
    let oldest = valid.iter().map(|v| v.0).min_by(f64::total_cmp)?;
    let newest = valid.iter().map(|v| v.0).max_by(f64::total_cmp)?;
    valid.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mid = valid.len() / 2;
    let value = if valid.len() % 2 == 0 {
        valid[mid - 1].1 / 2. + valid[mid].1 / 2.
    } else {
        valid[mid].1
    };
    Some(RankingObservation {
        value,
        observed_at: newest,
        expires_at: oldest + 300.,
        count: valid.len() as u64,
        probe: false,
    })
}
