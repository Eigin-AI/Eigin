//! Preserve the insertion order of Python witnesses without changing serde settings elsewhere.
use super::super::storage::{checked, digest};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, os::unix::fs::MetadataExt, path::Path};

pub(super) fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .context("Missing field")
}

pub(super) fn exact(v: &Value, keys: &str) -> Result<()> {
    let map = v.as_object().context("Expected object")?;
    ensure!(
        map.len() == keys.split_whitespace().count()
            && keys.split_whitespace().all(|k| map.contains_key(k)),
        "Unexpected fields"
    );
    Ok(())
}

pub(super) fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn members(v: &Value) -> usize {
    match v {
        Value::Object(m) => m.len() + m.values().map(members).sum::<usize>(),
        Value::Array(a) => a.iter().map(members).sum(),
        _ => 0,
    }
}

// Parse first. Every colon outside a JSON string must survive as a distinct map entry.
pub(crate) fn parse(raw: &[u8]) -> Result<(Value, String)> {
    let value: Value = serde_json::from_slice(raw)?;
    let mut quoted = false;
    let mut escaped = false;
    let mut count = 0;
    let mut compact = Vec::new();
    for &b in raw {
        if !quoted && b.is_ascii_whitespace() {
            continue;
        }
        compact.push(b);
        match (escaped, b) {
            (true, _) => escaped = false,
            (_, b'\\') => escaped = true,
            (_, b'"') => quoted = !quoted,
            (_, b':') if !quoted => count += 1,
            _ => (),
        }
    }
    ensure!(count == members(&value), "Duplicate key");
    Ok((value, String::from_utf8(compact)?))
}

pub(super) fn read(dir: &Path, name: &str) -> Result<(Value, String)> {
    let mut buf = Vec::new();
    checked(&dir.join(name), false)?
        .take(131073)
        .read_to_end(&mut buf)?;
    ensure!(buf.len() <= 131072, "Too large");
    parse(&buf)
}

pub(super) fn hash(s: &str) -> String {
    digest(s.as_bytes())
}

pub(super) fn trusted(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.canonicalize()? == path,
        "Expected canonical path"
    );
    let meta = path.metadata()?;
    ensure!(
        meta.uid() == rustix::process::geteuid().as_raw() && meta.mode() & 0o022 == 0,
        "Untrusted path"
    );
    Ok(())
}

pub(super) fn fingerprint(path: &Path, expected: &str, executable: bool) -> Result<()> {
    trusted(path)?;
    let meta = path.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 256 * 1024 * 1024,
        "Wrong file"
    );
    ensure!(!executable || meta.mode() & 0o100 != 0, "Not executable");
    let mut sha = Sha256::new();
    std::io::copy(&mut File::open(path)?.take(256 * 1024 * 1024 + 1), &mut sha)?;
    ensure!(
        format!("{:x}", sha.finalize()) == expected,
        "Digest mismatch"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_witness_with_nested_strings_and_duplicate_keys() {
        let (_, raw) = parse(br#"{ "z": [ "a : b", "a\":b" ], "a": { "job": true } }"#).unwrap();
        assert_eq!(raw, r#"{"z":["a : b","a\":b"],"a":{"job":true}}"#);
        assert!(parse(br#"{"agents":[{"pane":"a","\u0070ane":"b"}]}"#).is_err());
    }
}
