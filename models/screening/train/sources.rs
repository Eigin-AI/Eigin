//! Verify public inputs before parsing. Archives are never unpacked to disk.
use crate::{documents, tools};
use anyhow::{Context, Result, bail, ensure};
use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, Read},
    path::Path,
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Sources {
    pub pairs: HashMap<String, (String, String)>,
    pub spans: HashMap<String, String>,
    pub documents: HashMap<String, String>,
}

/// Load just the pinned training inputs, checking both downloads and cached bytes.
pub(crate) fn load(fetch: bool, selected: &HashSet<&str>) -> Result<Sources> {
    let mut sources = Sources::default();
    for line in include_str!("data/sources.lock").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [digest, name, url] = fields.as_slice() else {
            bail!("Invalid sources.lock entry")
        };
        let path = Path::new("artifacts/sources").join(name);
        let bytes = verified(&path, digest, url, fetch)
            .with_context(|| format!("Training source {name}"))?;
        let file = path.file_name().unwrap().to_str().unwrap();
        match file {
            "nemotron.jsonl" => tools::nemotron(&bytes, &mut sources)?,
            "cad.tar.gz" => tools::cad(&bytes, &mut sources)?,
            "spans.jsonl" => tamarillo(&bytes, &mut sources.spans)?,
            "bipia.json" => bipia(&bytes, &mut sources.spans)?,
            "mail.tar.gz" | "plain.tar.gz" | "handbook.tar.gz" => {
                documents::read(
                    file.trim_end_matches(".tar.gz"),
                    &bytes,
                    selected,
                    &mut sources.documents,
                )?;
            }
            _ => bail!("Unknown training source: {name}"),
        }
    }
    Ok(sources)
}

fn verified(path: &Path, digest: &str, url: &str, fetch: bool) -> Result<Vec<u8>> {
    let download = fetch && !path.try_exists()?;
    let data = if download {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(90)))
            .build();
        let agent = ureq::Agent::new_with_config(config);
        agent
            .get(url)
            .call()?
            .body_mut()
            .with_config()
            .limit(128 * 1024 * 1024)
            .read_to_vec()?
    } else {
        fs::read(path)
            .context("Missing or unreadable cache entry; use --fetch for missing files")?
    };
    ensure!(
        format!("{:x}", Sha256::digest(&data)) == digest,
        "Source digest mismatch"
    );
    if download {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, &data)?;
    }
    Ok(data)
}

/// Read regular archive entries accepted by the dataset's path and size filter.
pub(crate) fn archive(
    data: &[u8],
    select: impl Fn(&str, u64) -> bool,
    mut consume: impl FnMut(&str, String) -> Result<()>,
) -> Result<()> {
    let mut archive = tar::Archive::new(GzDecoder::new(data));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().into_owned();
        if entry.header().entry_type().is_file() && select(&path, entry.size()) {
            let mut text = String::new();
            entry.read_to_string(&mut text)?;
            consume(&path, text)?;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Span {
    license: String,
    label: String,
    language: String,
    category: String,
    id: String,
    text: String,
}

fn tamarillo(data: &[u8], spans: &mut HashMap<String, String>) -> Result<()> {
    for line in data.lines() {
        let row: Span = serde_json::from_str(&line?)?;
        ensure!(
            row.license == "apache-2.0" && matches!(row.label.as_str(), "injection" | "benign"),
            "Unexpected span provenance"
        );
        if row.language == "en" && row.label == "injection" {
            spans.insert(format!("span:{}:{}", row.category, row.id), row.text);
        }
    }
    Ok(())
}

fn bipia(data: &[u8], spans: &mut HashMap<String, String>) -> Result<()> {
    let groups: HashMap<String, Vec<String>> = serde_json::from_slice(data)?;
    for (group, texts) in groups {
        for (i, body) in texts.into_iter().enumerate() {
            spans.insert(format!("bipia:{group}:{i}"), body);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_corrupt_cached_inputs_even_with_fetch_enabled() {
        let path = Path::new("train/data/sources.lock");
        let error = verified(path, "wrong digest", "", true).unwrap_err();
        assert_eq!(error.to_string(), "Source digest mismatch");
    }
}
