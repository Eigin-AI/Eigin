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
    let report = predict_dev(&root)?;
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
