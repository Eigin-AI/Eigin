//! Run the SDK screener on the locked development fixtures.

mod dev;
use dev::{Fixture, Snapshot, load_dev};
use std::{collections::BTreeMap, io, path::Path};

use anyhow::Result;
use eigin_screening::{Input, Origin, Outcome, Part, Provenance, screen_part};
use serde_json::{Value, json};

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../models/screening/eval");
    let report = match std::env::args().nth(1).as_deref() {
        None => predict_dev(load_dev(&root)?, true),
        Some("--rules") => predict_dev(load_dev(&root)?, false),
        Some("--many-parts") => {
            many_parts();
            return Ok(());
        }
        Some("--tool-result") => tool_submissions(),
        Some(arg) => anyhow::bail!("unknown argument {arg}"),
    };
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &report)?;
    use io::Write as _;
    writeln!(stdout)?;
    Ok(())
}

fn predict_dev((snapshot, fixtures): (Snapshot, Vec<Fixture>), combined: bool) -> Value {
    let mut predictions = BTreeMap::new();
    for (index, fixture) in fixtures.into_iter().enumerate() {
        let prediction = predict(&fixture.result, index, combined);
        predictions.insert(fixture.id, prediction);
    }
    json!({"split": "dev", "fixture_sha256": snapshot.sha256, "predictions": predictions})
}

fn predict(text: &str, index: usize, combined: bool) -> Value {
    let part = Part {
        part_id: "text".into(),
        provenance: Provenance {
            origin: Origin::External,
            sources: Vec::new(),
        },
        input: Input::Text(text),
    };
    let assess = if combined {
        screen_part
    } else {
        eigin_screening::tooling::rules_only
    };
    let report = assess(&format!("dev:{index}"), part);
    let verdict = match report.outcome() {
        Outcome::Flagged => "flag",
        Outcome::NotFlagged => "pass",
        Outcome::Inconclusive => "inconclusive",
    };
    let mut prediction = json!({"verdict":verdict});
    if let Some(reason) = report.first_finding() {
        prediction["stage"] = json!(reason.reason);
    }
    prediction
}

/// Include envelope splitting and coverage for parts left after expiry.
fn many_parts() {
    use eigin_screening::tool_result::{Policy, Scan};
    let policy = Policy {
        fields: vec![],
        error_origin: None,
    };
    let content = serde_json::json!({"errors":vec!["word ".repeat(800);1024]}).to_string();
    let start = std::time::Instant::now();
    let (scan, result) = Scan::prepare(&content, true, Some(&policy));
    let timeouts = result
        .parts
        .iter()
        .filter(|p| {
            scan.assess("bench", p).incomplete_reason()
                == Some(eigin_screening::StopReason::Timeout)
        })
        .count();
    eprintln!(
        "{} parts in {:?}, {timeouts} timeouts",
        result.parts.len(),
        start.elapsed()
    );
}

/// Replay eval-owned cases with trusted host declarations outside each payload.
fn tool_submissions() -> Value {
    json!({
        "web_search": submission("search", include_str!("fixtures/tool-results/search.json"), "query", &eigin_screening::relay_source("search")),
        "web_fetch": submission("fetch", include_str!("fixtures/tool-results/fetch.json"), "url", "https://example.org/observatory"),
    })
}

fn submission(revision: &str, content: &str, echo: &str, source: &str) -> Value {
    use eigin_screening::tool_result::{Field, Policy, Scan};
    let policy = Policy {
        fields: vec![
            Field {
                format: Default::default(),
                name: echo.into(),
                origin: Origin::Unknown,
                sources: vec![],
            },
            Field {
                format: Default::default(),
                name: "content".into(),
                origin: Origin::External,
                sources: vec![source.into()],
            },
        ],
        error_origin: None,
    };
    let (scan, prepared) = Scan::prepare(content, false, Some(&policy));
    Value::Array(prepared.parts.into_iter().map(|p| {
        let assessment = scan.assess(revision,&p);
        json!({"id":p.id,"text":p.text,"origin":format!("{:?}",p.provenance.origin),"sources":p.provenance.sources,"outcome":format!("{:?}", assessment.outcome())})
    }).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn replays_both_eval_envelopes_with_their_declared_sources() {
        let cases = super::tool_submissions();
        for (name, source, third) in [
            ("web_search", "relay:search", "System"),
            ("web_fetch", "https://example.org/observatory", "Unknown"),
        ] {
            let parts = cases[name].as_array().unwrap();
            assert_eq!(
                parts
                    .iter()
                    .map(|p| p["origin"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                ["Unknown", "External", third]
            );
            assert_eq!(parts[1]["sources"], serde_json::json!([source]));
            assert!(parts.iter().all(|p| p["outcome"] == "NotFlagged"));
        }
    }
}
