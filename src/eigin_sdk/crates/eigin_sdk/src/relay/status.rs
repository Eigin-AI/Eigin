use serde::Deserialize;
use std::time::SystemTime;

/// Content-free model observations returned by the relay.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayModelStatusResponse {
    #[serde(deserialize_with = "deserialize_time")]
    pub generated_at: SystemTime,
    #[serde(deserialize_with = "deserialize_models")]
    pub models: Vec<RelayModelStatus>,
}

/// Status observations for one model.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayModelStatus {
    pub id: String,
    #[serde(default, deserialize_with = "tolerate")]
    pub traffic: Option<RelayObservationSummary>,
    #[serde(default, deserialize_with = "tolerate")]
    pub probes: Option<RelayObservationSummary>,
}

/// Measurement counts and observation freshness.
#[derive(Clone, Debug, Deserialize, uniffi::Record)]
pub struct RelayObservationSummary {
    #[serde(deserialize_with = "deserialize_time")]
    pub sampled_at: SystemTime,
    #[serde(deserialize_with = "deserialize_time")]
    pub expires_at: SystemTime,
    #[serde(default, deserialize_with = "nonnegative_i64")]
    pub success_count: i64,
    #[serde(default, deserialize_with = "nonnegative_i64")]
    pub failure_count: i64,
    #[serde(default, deserialize_with = "nonnegative_i64")]
    pub ttft_sample_count: i64,
    #[serde(default, deserialize_with = "nonnegative_i64")]
    pub throughput_sample_count: i64,
    #[serde(default, deserialize_with = "optional_time")]
    pub ttft_sampled_at: Option<SystemTime>,
    #[serde(default, deserialize_with = "optional_time")]
    pub tps_sampled_at: Option<SystemTime>,
    #[serde(
        default,
        rename = "ttft_p50_ms",
        deserialize_with = "optional_nonnegative"
    )]
    pub ttft: Option<f64>,
    #[serde(default, rename = "tps_p50", deserialize_with = "optional_positive")]
    pub tps: Option<f64>,
}

fn nonnegative_i64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_i64()
        .unwrap_or_default()
        .max(0))
}

fn optional_nonnegative<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 0.0))
}

fn optional_positive<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0))
}

fn optional_time<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<SystemTime>, D::Error> {
    let raw = serde_json::Value::deserialize(d)?;
    let value = raw.as_str();
    Ok(value.and_then(|s| parse_time(s).ok()))
}

fn deserialize_models<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<RelayModelStatus>, D::Error> {
    let values = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(values
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

fn parse_time(value: &str) -> Result<SystemTime, String> {
    let parsed = chrono::DateTime::parse_from_rfc3339(value).map_err(|e| e.to_string())?;
    Ok(parsed.into())
}

fn tolerate<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

fn deserialize_time<'de, D: serde::Deserializer<'de>>(d: D) -> Result<SystemTime, D::Error> {
    let s = String::deserialize(d)?;
    parse_time(&s).map_err(serde::de::Error::custom)
}
