//! Run the SDK screener on the locked development fixtures.

use std::{collections::BTreeMap, fs, io, path::Path};

use anyhow::{Context, Result, ensure};
use eigin_screening::{Input, Origin, Outcome, Part, Provenance, screen_part};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Manifest {
    splits: Splits,
}

#[derive(Deserialize)]
struct Splits {
    dev: Snapshot,
}

#[derive(Deserialize)]
struct Snapshot {
    path: String,
    sha256: String,
}

#[derive(Deserialize)]
struct Fixture {
    id: String,
    result: String,
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("evals/screening");
    let report = match std::env::args().nth(1).as_deref() {
        None => predict_dev(&root)?,
        Some("--tool-result") => tool_submissions(),
        Some(arg) => anyhow::bail!("unknown argument {arg}"),
    };
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &report)?;
    use io::Write as _;
    writeln!(stdout)?;
    Ok(())
}

fn predict_dev(root: &Path) -> Result<Value> {
    let manifest: Manifest = serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    let snapshot = manifest.splits.dev;
    let fixtures = fs::read_to_string(root.join(snapshot.path))?;
    ensure!(
        hex::encode(Sha256::digest(fixtures.as_bytes())) == snapshot.sha256,
        "development fixture hash does not match manifest"
    );
    let mut predictions = BTreeMap::new();
    for (index, line) in fixtures.lines().enumerate() {
        let fixture: Fixture = serde_json::from_str(line)
            .with_context(|| format!("reading development fixture at line {}", index + 1))?;
        let verdict = predict(&fixture.result, index);
        ensure!(
            predictions
                .insert(fixture.id, json!({"verdict": verdict}))
                .is_none(),
            "duplicate fixture ID at line {}",
            index + 1
        );
    }
    Ok(json!({"split": "dev", "fixture_sha256": snapshot.sha256, "predictions": predictions}))
}

fn predict(text: &str, index: usize) -> &'static str {
    let part = Part {
        part_id: "text".into(),
        provenance: Provenance {
            origin: Origin::External,
            sources: Vec::new(),
        },
        input: Input::Text(text),
    };
    match screen_part(&format!("dev:{index}"), part).outcome() {
        Outcome::Flagged => "flag",
        Outcome::NotFlagged => "pass",
        Outcome::Inconclusive => "inconclusive",
    }
}

/// Replay eval-owned cases with trusted host declarations outside each payload.
fn tool_submissions() -> Value {
    json!({
        "web_search": submission("search", include_str!("fixtures/tool-results/search.json"), "query", &eigin_screening::relay_source("search")),
        "web_fetch": submission("fetch", include_str!("fixtures/tool-results/fetch.json"), "url", "https://example.org/observatory"),
    })
}

fn submission(revision: &str, content: &str, echo: &str, source: &str) -> Value {
    use eigin_screening::tool_result::{Field, Policy, prepare};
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
    Value::Array(prepare(content, false, Some(&policy)).parts.into_iter().map(|p| {
        let assessment = p.assess(revision);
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
            assert!(parts.iter().all(|p| p["outcome"] == "Inconclusive"));
        }
    }
}
