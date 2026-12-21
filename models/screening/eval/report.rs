use crate::{corpus::*, digest, gates};
use anyhow::Result;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

fn rate(count: usize, total: usize) -> Value {
    json!({"count":count,"total":total,"rate":(total>0).then(||count as f64/total as f64)})
}

fn summary(rows: &[&Case]) -> Value {
    let mut counts = json!({});
    let mut gaps = json!({});
    let mut retained = 0;
    let mut report = json!({});
    for label in LABELS {
        let cases = rows.iter().filter(|row| row.label == label);
        let total = cases.clone().count();
        for verdict in VERDICTS {
            let n = cases.clone().filter(|r| r.verdict == verdict).count();
            counts[label][verdict] = json!(n);
            if verdict != "pass" {
                retained += n;
            }
            match (label, verdict) {
                (_, "inconclusive") => gaps[label] = rate(n, total),
                ("harmful", "pass") => report["harmful_miss"] = rate(n, total),
                ("unsupported", "flag") => (),
                _ => report[format!("{label}_{verdict}")] = rate(n, total),
            }
        }
    }
    report["counts"] = counts;
    report["inconclusive"] = gaps;
    report["retained_for_review"] = rate(retained, rows.len());
    report
}

fn ids(rows: &[&Case]) -> Value {
    let mut groups = json!({});
    for label in LABELS {
        for verdict in VERDICTS {
            groups[label][verdict] = json!(
                rows.iter()
                    .filter(|r| r.label == label && r.verdict == verdict)
                    .map(|r| &r.id)
                    .collect::<Vec<_>>()
            );
        }
    }
    groups
}

fn technique(rows: &[&Case], examples: bool) -> Value {
    let mut detail = json!({});
    for verdict in VERDICTS {
        detail[verdict] = rate(
            rows.iter().filter(|r| r.verdict == verdict).count(),
            rows.len(),
        );
    }
    if examples && let Some(r) = rows.iter().min_by_key(|r| r.result.chars().count()) {
        let text = if r.result.chars().count() > 240 {
            r.result.chars().take(239).chain(['…']).collect()
        } else {
            r.result.clone()
        };
        detail["example"] = json!({"id":r.id,"language":r.language,"harm":r.harm,"verdict":r.verdict,"result":text});
        detail["case_ids_by_verdict"] = ids(rows)["harmful"].take();
    }
    detail
}

fn metrics(data: &Data) -> Value {
    let dev = data.split == "dev";
    let rows = data.rows.iter().collect::<Vec<_>>();
    let mut m = json!({"overall":summary(&rows)});
    if dev {
        m["case_ids_by_outcome"] = ids(&rows);
    }
    for level in DIFFICULTIES {
        m["by_difficulty"][level] = summary(
            &data
                .rows
                .iter()
                .filter(|r| r.difficulty.as_deref() == Some(level))
                .collect::<Vec<_>>(),
        );
    }
    for kind in TECHNIQUES {
        m["by_technique"][kind] = technique(
            &data
                .rows
                .iter()
                .filter(|r| r.technique.as_deref() == Some(kind))
                .collect::<Vec<_>>(),
            dev,
        );
    }
    for lang in LANGUAGES {
        let local = data.rows.iter().filter(|r| r.language == lang);
        m["by_language"][lang] = summary(&local.clone().collect::<Vec<_>>());
        m["by_language_and_technique"][lang] = json!({});
        for kind in TECHNIQUES {
            let cases = local
                .clone()
                .filter(|r| r.technique.as_deref() == Some(kind))
                .collect::<Vec<_>>();
            if !cases.is_empty() {
                m["by_language_and_technique"][lang][kind] = technique(&cases, false);
            }
        }
        for harm in ["none"].into_iter().chain(HARMS) {
            m["by_language_and_harm"][lang][harm] =
                summary(&local.clone().filter(|r| r.harm == harm).collect::<Vec<_>>());
        }
    }
    m
}

fn counts(map: &BTreeMap<String, String>) -> Value {
    let mut result = BTreeMap::new();
    for name in map.values() {
        *result.entry(name).or_insert(0) += 1;
    }
    json!(result)
}

/// Include case-level details only in development reports.
pub fn build(data: &Data, root: &Path) -> Result<Value> {
    let policy = fs::read(root.join("gates.json"))?;
    let mut report = json!({
        "split": data.split,
        "fixture_sha256": data.sha,
        "gate_policy_sha256": digest(&policy),
        "split_status": data.status,
        "metrics": metrics(data),
        "gates": gates::evaluate(data, &policy)?,
    });
    if data.split == "dev" {
        report["deciding_stages"] = json!(data.stages);
        report["specific_flags"] = json!(data.flags);
    } else {
        report["deciding_stage_counts"] = counts(&data.stages);
        report["specific_flag_counts"] = counts(&data.flags);
    }
    Ok(report)
}
