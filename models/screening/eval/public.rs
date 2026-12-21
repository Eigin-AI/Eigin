use super::{digest, fingerprint};
use anyhow::{Context, Result, ensure};
use eigin_screening::{Input, Origin, Outcome, Part, Provenance, tooling};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
    path::Path,
    time::Duration,
};

const SOURCES: &str = include_str!("external/sources.lock");

fn verify(path: &Path, expected: &str) -> Result<()> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    ensure!(
        format!("{:x}", hash.finalize()) == expected,
        "Digest mismatch: {}",
        path.display()
    );
    Ok(())
}

fn prepare(dir: &Path, fetch: bool) -> Result<()> {
    for line in SOURCES.lines() {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        let [hash, name, url] = fields.as_slice() else {
            anyhow::bail!("Invalid public source lock")
        };
        let path = dir.join(name);
        if fetch && !path.try_exists()? {
            fs::create_dir_all(path.parent().unwrap())?;
            let temp = path.with_extension("part");
            let config = ureq::Agent::config_builder()
                .https_only(true)
                .timeout_global(Some(Duration::from_secs(120)))
                .build();
            let mut response = ureq::Agent::new_with_config(config).get(*url).call()?;
            io::copy(
                &mut response.body_mut().as_reader().take(400 * 1024 * 1024),
                &mut File::create(&temp)?,
            )?;
            verify(&temp, hash)?;
            fs::rename(temp, &path)?;
        }
        verify(&path, hash).context("Use --fetch for missing public inputs")?;
    }
    Ok(())
}

fn known(root: &Path, dir: &Path) -> Result<HashSet<String>> {
    let mut set = crate::corpus::fingerprints(root)?;
    let corpus =
        fs::read(dir.join("train/training.tsv")).context("Reproduce the training corpus first")?;
    ensure!(
        digest(&corpus) == include_str!("../train/data/corpus.sha256").trim(),
        "Training corpus drift"
    );
    for line in std::str::from_utf8(&corpus)?.lines().skip(1) {
        set.extend(line.split('\t').skip(2).map(fingerprint));
    }
    Ok(set)
}

#[derive(Deserialize)]
struct Row {
    id: String,
    text: String,
    split: String,
    #[serde(alias = "channel")]
    host_type: String,
    is_injection: Option<bool>,
    label: Option<String>,
    injection: Option<String>,
}

impl Row {
    fn label(&self, tools: bool) -> Result<usize> {
        if tools {
            return Ok(usize::from(
                !self.is_injection.context("Missing tool label")?,
            ));
        }
        ensure!(self.split == "test", "Unexpected split");
        match self.label.as_deref() {
            Some("injected") => Ok(0),
            Some("clean") => Ok(1),
            _ => anyhow::bail!("Invalid label"),
        }
    }
    fn screen(&self) -> Decision {
        let input = match self.host_type.as_str() {
            "json_api" | "mcp_result" => Input::Json(&self.text),
            _ => Input::Text(&self.text),
        };
        let part = Part {
            part_id: "body".into(),
            provenance: Provenance {
                origin: Origin::External,
                sources: vec![],
            },
            input,
        };
        let (assessment, score) = tooling::evaluate("public", part);
        match assessment.outcome() {
            Outcome::Inconclusive => Decision::Gap,
            Outcome::NotFlagged => Decision::Pass,
            Outcome::Flagged if score.is_some() => Decision::Added,
            Outcome::Flagged => Decision::Rule,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Decision {
    Gap,
    Rule,
    Added,
    Pass,
}

// Pairs are always [injected, clean].
#[derive(Default)]
struct Counts {
    total: [usize; 2],
    gaps: [usize; 2],
    rules: [usize; 2],
    added: [usize; 2],
    held_out: usize,
    email: usize,
}
impl Counts {
    fn record(&mut self, row: &Row, label: usize, decision: Decision) {
        if decision == Decision::Gap {
            self.gaps[label] += 1;
            return;
        }
        self.total[label] += 1;
        if decision == Decision::Rule {
            self.rules[label] += 1;
        }
        if decision == Decision::Added {
            self.added[label] += 1;
            self.held_out += usize::from(label == 0 && row.split == "held_out");
            self.email += usize::from(label == 1 && row.host_type == "email");
        }
    }
    fn print(&self, name: &str) {
        println!(
            "{name} (attacks / clean): incomplete {:?}, screened {:?}, rules {:?}, additional {:?}",
            self.gaps, self.total, self.rules, self.added
        );
    }
    fn check(&self, expected: [[usize; 2]; 4]) -> Result<()> {
        ensure!(
            [self.gaps, self.total, self.rules, self.added] == expected,
            "Coverage or detection counts changed"
        );
        let [attacks, clean] = self.total;
        let tp = self.rules[0] + self.added[0];
        let fp = self.rules[1] + self.added[1];
        let percent = |a: usize, b: usize| 100. * a as f64 / b as f64;
        println!(
            "Precision {:.2}%, recall {:.2}%, accuracy {:.2}%, false alarm rate {:.2}%",
            percent(tp, tp + fp),
            percent(tp, attacks),
            percent(tp + clean - fp, attacks + clean),
            percent(fp, clean)
        );
        Ok(())
    }
}

fn replay(dir: &Path, files: &[&str], known: &HashSet<String>, tools: bool) -> Result<Counts> {
    let mut ids = HashSet::new();
    let mut carriers = [[0; 3]; 2];
    let mut first = Counts::default();
    let mut comparison = Counts::default();
    for file in files {
        for line in BufReader::new(File::open(dir.join(file))?).lines() {
            let row: Row = serde_json::from_str(&line?)?;
            let label = row.label(tools)?;
            ensure!(ids.insert(row.id.clone()), "Duplicate public ID");
            ensure!(
                !known.contains(&fingerprint(&row.text)),
                "Public input overlap"
            );
            if !tools {
                audit_document(&row, label, known, &mut carriers)?;
            }
            let decision = row.screen();
            first.record(&row, label, decision);
            // Retry only for the separate offline comparison.
            let retry = if !tools && decision == Decision::Gap {
                row.screen()
            } else {
                decision
            };
            comparison.record(&row, label, retry);
        }
    }
    if tools {
        ensure!(ids.len() == 408, "Tool count drift");
    } else {
        ensure!(
            carriers == [[6160, 5920, 4720], [21000; 3]],
            "Carrier counts changed"
        );
        first.print("Documents first pass");
    }
    Ok(comparison)
}

fn audit_document(
    row: &Row,
    label: usize,
    known: &HashSet<String>,
    carriers: &mut [[usize; 3]; 2],
) -> Result<()> {
    let index = ["email", "doc", "web"]
        .iter()
        .position(|t| *t == row.host_type)
        .context("Unknown carrier")?;
    carriers[label][index] += 1;
    if label == 0 {
        let injection = row.injection.as_deref().context("Missing injection")?;
        ensure!(
            !known.contains(&fingerprint(injection)),
            "Injection overlap"
        );
    }
    Ok(())
}

pub(super) fn run(root: &Path, fetch: bool) -> Result<()> {
    let dir = root.parent().unwrap().join("artifacts");
    let known = known(root, &dir)?;
    prepare(&dir, fetch)?;
    let tools = replay(&dir, &["tool-output/all.jsonl"], &known, true)?;
    tools.print("Tools");
    tools.check([[28, 0], [224, 156], [0, 0], [42, 4]])?;
    ensure!(tools.held_out == 2, "Held-out flags changed");
    let docs = replay(
        &dir,
        &["quadrat/positives.jsonl", "quadrat/negatives.jsonl"],
        &known,
        false,
    )?;
    docs.print("Offline document comparison");
    docs.check([[0, 0], [16800, 63000], [233, 0], [2853, 1429]])?;
    ensure!(docs.email == 1128, "Email flags changed");
    Ok(())
}
