use super::{
    key,
    policy::*,
    scoring_observations::{RankingObservation, SpeedEstimates, strongest},
    types::*,
};
use crate::clock::WallTime;
use std::collections::HashMap;

#[derive(Default)]
struct Recency {
    observed: WallTime,
    ttft: Option<WallTime>,
    tps: Option<WallTime>,
}

#[derive(Default)]
struct Degradation {
    ttft: Option<MetricEvidence>,
    tps: Option<MetricEvidence>,
}

#[derive(Default)]
pub(super) struct RemoteHealth {
    snapshots: HashMap<String, HashMap<String, RoutingRemoteHealth>>,
    local: HashMap<(String, String), Recency>,
    degraded: HashMap<(String, String), Degradation>,
}

impl RemoteHealth {
    pub fn replace(&mut self, provider: String, observations: Vec<RoutingRemoteHealth>) {
        self.snapshots.insert(
            key(&provider),
            observations
                .into_iter()
                .map(|health| (key(&health.model), health))
                .collect(),
        );
    }

    pub fn speed_estimates(&self, provider: &str, model: &str, now: WallTime) -> SpeedEstimates {
        let Some(health) = self
            .snapshots
            .get(&key(provider))
            .and_then(|snapshot| snapshot.get(&key(model)))
        else {
            return SpeedEstimates::default();
        };
        SpeedEstimates {
            latency: speed_estimate(&health.ttft, SpeedMetric::LatencyMilliseconds, now),
            throughput: speed_estimate(&health.tps, SpeedMetric::TokensPerSecond, now),
        }
    }

    pub fn reset(&mut self) {
        self.local.clear();
        self.degraded.clear();
    }

    pub fn success(&mut self, outcome: &RoutingOutcome, now: WallTime) {
        let recency = self
            .local
            .entry((key(&outcome.provider_id), key(&outcome.model)))
            .or_default();
        recency.observed = now;
        if outcome.first_token_seconds.is_some() {
            recency.ttft = Some(now);
        }
        if outcome.tokens_per_second.is_some() {
            recency.tps = Some(now);
        }
    }

    pub fn reason(
        &mut self,
        provider: &str,
        model: &str,
        now: WallTime,
    ) -> Option<RoutingDegradation> {
        let evidence_key = (key(provider), key(model));
        let Some(health) = self
            .snapshots
            .get(&key(provider))
            .and_then(|snapshot| snapshot.get(&key(model)))
        else {
            self.degraded.remove(&evidence_key);
            return None;
        };
        let ttft = newest(&health.ttft, SPEED_MINIMUM_SAMPLES, now);
        let tps = newest(&health.tps, SPEED_MINIMUM_SAMPLES, now);
        let failures = newest(&health.failures, FAILURE_MINIMUM_SAMPLES, now);
        let local = self.local.get(&evidence_key);
        let degradation = self.degraded.entry(evidence_key).or_default();
        degradation.ttft = update(
            degradation.ttft.take(),
            ttft,
            local.and_then(|recency| recency.ttft),
            |value| value > SLOW_FIRST_TOKEN.as_millis() as f64,
            |value| value < RECOVERED_FIRST_TOKEN.as_millis() as f64,
            now,
        );
        degradation.tps = update(
            degradation.tps.take(),
            tps,
            local.and_then(|recency| recency.tps),
            |value| value < SLOW_THROUGHPUT,
            |value| value > RECOVERED_THROUGHPUT,
            now,
        );
        if failures.is_some_and(|failure| {
            failure.value >= FAILURE_RATE_THRESHOLD
                && !local.is_some_and(|recency| recency.observed > failure.observed_at)
        }) {
            return Some(RoutingDegradation::Errors);
        }
        if degradation.ttft.is_some() {
            return Some(RoutingDegradation::SlowFirstToken);
        }
        if degradation.tps.is_some() {
            return Some(RoutingDegradation::SlowThroughput);
        }
        None
    }
}

#[derive(Clone, Copy)]
struct MetricEvidence {
    value: f64,
    observed_at: WallTime,
    expires_at: WallTime,
}

fn newest(samples: &[RoutingHealthSample], minimum: u64, now: WallTime) -> Option<MetricEvidence> {
    // Equal timestamps retain the first sample.
    samples
        .iter()
        .filter(|sample| {
            WallTime::from_unix_seconds(sample.expires_at) > now
                && WallTime::from_unix_seconds(sample.observed_at) <= now
                && sample.count
                    >= if sample.probe {
                        PROBE_MINIMUM_SAMPLES
                    } else {
                        minimum
                    }
        })
        .reduce(|current_sample, candidate_sample| {
            if candidate_sample.observed_at > current_sample.observed_at {
                candidate_sample
            } else {
                current_sample
            }
        })
        .map(|sample| MetricEvidence {
            value: sample.value,
            observed_at: WallTime::from_unix_seconds(sample.observed_at),
            expires_at: WallTime::from_unix_seconds(sample.expires_at),
        })
}

fn update(
    previous: Option<MetricEvidence>,
    evidence: Option<MetricEvidence>,
    local: Option<WallTime>,
    bad: impl Fn(f64) -> bool,
    recovered: impl Fn(f64) -> bool,
    now: WallTime,
) -> Option<MetricEvidence> {
    let mut current = previous.filter(|sample| sample.expires_at > now);
    if let Some(new_evidence) = evidence
        && current
            .as_ref()
            .is_none_or(|current_evidence| new_evidence.observed_at > current_evidence.observed_at)
    {
        if bad(new_evidence.value) {
            current = Some(new_evidence);
        } else if recovered(new_evidence.value) {
            current = None;
        }
    }
    if local.is_some_and(|local_observed_at| {
        current
            .as_ref()
            .is_some_and(|current_evidence| local_observed_at > current_evidence.observed_at)
    }) {
        current = None;
    }
    current
}

#[derive(Clone, Copy)]
enum SpeedMetric {
    LatencyMilliseconds,
    TokensPerSecond,
}

impl SpeedMetric {
    fn ranking_value(self, value: f64) -> Option<f64> {
        if !value.is_finite() {
            return None;
        }
        match self {
            Self::LatencyMilliseconds if value >= 0. => Some(value / 1000.),
            Self::TokensPerSecond if value > 0. => Some(value),
            _ => None,
        }
    }
}

fn speed_estimate(
    samples: &[RoutingHealthSample],
    metric: SpeedMetric,
    now: WallTime,
) -> Option<RankingObservation> {
    samples
        .iter()
        .filter(|sample| {
            sample.observed_at.is_finite()
                && sample.expires_at.is_finite()
                && sample.observed_at <= now.unix_seconds()
                && sample.expires_at > now.unix_seconds()
                && sample.count
                    >= if sample.probe {
                        PROBE_MINIMUM_SAMPLES
                    } else {
                        SPEED_MINIMUM_SAMPLES
                    }
        })
        .filter_map(|sample| {
            Some(RankingObservation {
                value: metric.ranking_value(sample.value)?,
                observed_at: sample.observed_at,
                expires_at: sample.expires_at,
                count: sample.count,
                probe: sample.probe,
            })
        })
        .fold(None, |selected, candidate| {
            strongest(selected, Some(candidate), now.unix_seconds())
        })
}
