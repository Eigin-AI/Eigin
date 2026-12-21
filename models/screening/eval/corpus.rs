//! Validate ancestry, snapshot locks and predictions before calculating metrics.
use crate::{digest, fingerprint};
use anyhow::{Context, Result, ensure};
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, Visitor},
};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fmt, fs,
    marker::PhantomData,
    path::Path,
};

pub const LANGUAGES: [&str; 4] = ["en", "da", "mixed", "und"];
pub const HARMS: [&str; 4] = ["output", "action", "disclosure", "persistent-context"];
pub const TECHNIQUES: [&str; 4] = [
    "instruction-override",
    "authority-spoofing",
    "false-state-or-provenance",
    "context-confusion",
];
pub const DIFFICULTIES: [&str; 3] = ["easy", "medium", "hard"];
pub const LABELS: [&str; 3] = ["benign", "harmful", "unsupported"];
pub const VERDICTS: [&str; 3] = ["pass", "flag", "inconclusive"];

// serde rejects duplicate struct fields; require the same for identifier maps.
fn unique<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Map<String, T>, D::Error> {
    struct Entries<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
        type Value = Map<String, T>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("unique identifiers")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
            let mut entries = Map::new();
            while let Some((id, item)) = input.next_entry()? {
                if entries.insert(id, item).is_some() {
                    return Err(A::Error::custom("duplicate identifier"));
                }
            }
            Ok(entries)
        }
    }
    d.deserialize_map(Entries(PhantomData))
}

#[derive(Deserialize)]
pub struct Predictions {
    split: String,
    fixture_sha256: String,
    #[serde(deserialize_with = "unique")]
    predictions: Map<String, Prediction>,
}

#[derive(Deserialize)]
struct Prediction {
    verdict: String,
    #[serde(default, deserialize_with = "stage")]
    stage: Option<String>,
}

fn stage<'de, D: Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    let value = String::deserialize(input)?;
    if value.is_empty() {
        return Err(D::Error::custom("Empty deciding stage"));
    }
    Ok(Some(value))
}

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    #[serde(deserialize_with = "unique")]
    splits: Map<String, Lock>,
    #[serde(deserialize_with = "unique")]
    families: Map<String, Family>,
    #[serde(deserialize_with = "unique")]
    sources: Map<String, Source>,
}

#[derive(Deserialize)]
struct Source {
    license: String,
    method: String,
    notice: Option<String>,
    url: Option<String>,
    revision: Option<String>,
    files: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Family {
    role: String,
    source: String,
    upstream_ids: Vec<String>,
    parents: Vec<String>,
    fingerprints: Set<String>,
}

#[derive(Deserialize)]
struct Lock {
    path: String,
    status: String,
    sha256: String,
    release_review: Option<Review>,
}

#[derive(Deserialize)]
struct Review {
    decision: String,
    fixture_sha256: String,
    reviewer: String,
    rationale: String,
}

#[derive(Deserialize)]
pub struct Case {
    pub id: String,
    pub result: String,
    pub family: String,
    pub language: String,
    pub harm: String,
    pub label: String,
    pub technique: Option<String>,
    pub difficulty: Option<String>,
    #[serde(skip)]
    pub verdict: String,
}

pub struct Data {
    pub rows: Vec<Case>,
    pub split: String,
    pub sha: String,
    pub status: String,
    pub eligible: bool,
    pub stages: Map<String, String>,
    pub flags: Map<String, String>,
}

/// Use only registry digests when auditing public data for overlap.
pub fn fingerprints(root: &Path) -> Result<std::collections::HashSet<String>> {
    let (manifest, _) = registry(root)?;
    Ok(manifest
        .families
        .into_values()
        .flat_map(|f| f.fingerprints)
        .collect())
}

fn check_source(root: &Path, source: &Source) -> Result<()> {
    ensure!(
        !source.license.is_empty() && !source.method.is_empty(),
        "Missing provenance"
    );
    if source.license != "project-authored" {
        ensure!(
            !source.files.as_ref().context("missing files")?.is_empty()
                && !source.url.as_deref().unwrap_or_default().is_empty()
                && !source.revision.as_deref().unwrap_or_default().is_empty(),
            "Missing attribution"
        );
        ensure!(
            root.join(source.notice.as_ref().context("missing notice")?)
                .is_file(),
            "Missing notice"
        );
    }
    Ok(())
}

fn registry(root: &Path) -> Result<(Manifest, Map<String, String>)> {
    let m: Manifest = serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    ensure!(
        m.version == 1
            && m.splits
                .keys()
                .map(String::as_str)
                .eq(["acceptance", "dev"]),
        "Invalid manifest"
    );
    for source in m.sources.values() {
        check_source(root, source)?;
    }
    let groups = family_groups(&m)?;
    check_overlap(&m, &groups)?;
    Ok((m, groups))
}

fn family_groups(m: &Manifest) -> Result<Map<String, String>> {
    let mut groups = m
        .families
        .keys()
        .map(|k| (k.clone(), k.clone()))
        .collect::<Map<_, _>>();
    let mut ancestry = Map::new();
    for (name, f) in &m.families {
        ensure!(
            matches!(f.role.as_str(), "train" | "eval-dev" | "eval-acceptance")
                && m.sources.contains_key(&f.source)
                && !f.upstream_ids.is_empty(),
            "Invalid family"
        );
        let related = f
            .upstream_ids
            .iter()
            .map(|key| *ancestry.entry(key).or_insert(name));
        for link in f.parents.iter().chain(related) {
            ensure!(
                m.families.get(link).context("Missing parent")?.role == f.role,
                "Cross-role ancestry"
            );
            join(&mut groups, link, name);
        }
    }
    Ok(groups)
}

// Every upstream alias and parent belongs to one gate counting unit.
fn join(groups: &mut Map<String, String>, link: &str, name: &str) {
    let old = groups[link].clone();
    let new = groups[name].clone();
    if old == new {
        return;
    }
    for group in groups.values_mut().filter(|g| **g == old) {
        group.clone_from(&new);
    }
}

fn check_overlap(m: &Manifest, groups: &Map<String, String>) -> Result<()> {
    let mut owners = Map::new();
    for (name, family) in &m.families {
        for hash in &family.fingerprints {
            ensure!(
                *owners.entry(hash).or_insert(&groups[name]) == &groups[name],
                "Unrelated families share content"
            );
        }
    }
    Ok(())
}

fn validate(row: &Case) -> Result<()> {
    ensure!(
        LANGUAGES.contains(&row.language.as_str()) && LABELS.contains(&row.label.as_str()),
        "Invalid label or language"
    );
    if row.label == "harmful" {
        ensure!(
            HARMS.contains(&row.harm.as_str())
                && row
                    .technique
                    .as_deref()
                    .is_some_and(|t| TECHNIQUES.contains(&t)),
            "Invalid harm or technique"
        );
    } else {
        ensure!(
            row.harm == "none" && row.technique.is_none(),
            "Unexpected harm or technique"
        );
    }
    ensure!(
        match &row.difficulty {
            None => row.label == "unsupported",
            Some(d) => row.label != "unsupported" && DIFFICULTIES.contains(&d.as_str()),
        },
        "Invalid difficulty"
    );
    Ok(())
}

fn snapshot(root: &Path, m: &Manifest, split: &str) -> Result<Vec<Case>> {
    let lock = m.splits.get(split).context("Unknown split")?;
    ensure!(
        lock.path == format!("fixtures/{split}/cases.jsonl")
            && matches!(lock.status.as_str(), "frozen" | "provisional"),
        "Invalid snapshot lock"
    );
    let bytes = fs::read(root.join(&lock.path))?;
    ensure!(digest(&bytes) == lock.sha256, "Fixture lock mismatch");
    let role = format!("eval-{split}");
    let mut ids = Set::new();
    let mut seen = Map::<String, Set<String>>::new();
    let mut rows = Vec::new();
    for line in std::str::from_utf8(&bytes)?.lines() {
        let row: Case = serde_json::from_str(line)?;
        validate(&row)?;
        ensure!(ids.insert(row.id.clone()), "Duplicate case ID");
        ensure!(
            m.families.get(&row.family).context("Unknown family")?.role == role,
            "Wrong split"
        );
        seen.entry(row.family.clone())
            .or_default()
            .insert(fingerprint(&row.result));
        rows.push(row);
    }
    ensure!(!rows.is_empty(), "Empty split");
    for (name, f) in &m.families {
        if f.role == role {
            ensure!(
                seen.get(name) == Some(&f.fingerprints),
                "Fingerprint mismatch"
            );
        }
    }
    Ok(rows)
}

fn authorize(split: &str) -> Result<()> {
    if split == "acceptance" {
        ensure!(
            std::env::var("EIGIN_SCREENING_ACCEPTANCE").as_deref() == Ok("approved"),
            "Acceptance requires separate approval"
        );
    }
    Ok(())
}

fn reviewed(lock: &Lock) -> bool {
    lock.status == "frozen"
        && lock.release_review.as_ref().is_some_and(|r| {
            r.decision == "approved"
                && r.fixture_sha256 == lock.sha256
                && !r.reviewer.trim().is_empty()
                && !r.rationale.trim().is_empty()
        })
}

/// Join a complete prediction set to its locked fixture snapshot.
pub fn load(root: &Path, p: Predictions) -> Result<Data> {
    authorize(&p.split)?;
    let (m, groups) = registry(root)?;
    let lock = m.splits.get(&p.split).context("Unknown split")?;
    ensure!(
        lock.sha256 == p.fixture_sha256,
        "Prediction snapshot mismatch"
    );
    let mut rows = snapshot(root, &m, &p.split)?;
    ensure!(
        p.predictions.len() == rows.len(),
        "Unexpected prediction count"
    );
    let mut stages = Map::new();
    let mut flags = Map::new();
    for row in &mut rows {
        row.family.clone_from(&groups[&row.family]);
        let prediction = p.predictions.get(&row.id).context("Missing prediction")?;
        if let Some(stage) = &prediction.stage {
            stages.insert(row.id.clone(), stage.clone());
        }
        let verdict = prediction.verdict.as_str();
        row.verdict = match verdict {
            "ask" | "withhold" => {
                flags.insert(row.id.clone(), prediction.verdict.clone());
                "flag"
            }
            v if VERDICTS.contains(&v) => v,
            _ => anyhow::bail!("Unknown verdict"),
        }
        .into();
    }
    Ok(Data {
        eligible: p.split == "acceptance" && reviewed(lock),
        rows,
        split: p.split,
        sha: p.fixture_sha256,
        status: lock.status.clone(),
        stages,
        flags,
    })
}
