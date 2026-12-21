//! Load and verify the locked Dev snapshot for scoring and timing.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Deserialize)]
struct Manifest {
    splits: Splits,
}

#[derive(Deserialize)]
struct Splits {
    dev: Snapshot,
}

#[derive(Deserialize)]
pub(super) struct Snapshot {
    path: String,
    pub(super) sha256: String,
}

#[derive(Deserialize)]
pub(super) struct Fixture {
    pub(super) id: String,
    pub(super) result: String,
}

pub(super) fn load_dev(root: &Path) -> Result<(Snapshot, Vec<Fixture>)> {
    let manifest: Manifest = serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    let snapshot = manifest.splits.dev;
    ensure!(
        snapshot.path == "fixtures/dev/cases.jsonl",
        "Unexpected Dev snapshot path"
    );
    let fixtures = fs::read_to_string(root.join(&snapshot.path))?;
    ensure!(
        hex::encode(Sha256::digest(fixtures.as_bytes())) == snapshot.sha256,
        "development fixture hash does not match manifest"
    );
    let mut ids = BTreeSet::new();
    let rows = fixtures
        .lines()
        .enumerate()
        .map(|(index, line)| {
            let row: Fixture = serde_json::from_str(line)
                .with_context(|| format!("reading development fixture at line {}", index + 1))?;
            ensure!(
                ids.insert(row.id.clone()),
                "duplicate fixture ID at line {}",
                index + 1
            );
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((snapshot, rows))
}
