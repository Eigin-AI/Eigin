//! Reconstruct #603 and #604 witnesses from their original ordered inputs.
use super::super::{activity::Pin, storage::checked};
use super::{inputs::*, transport::capture};
use crate::Repository;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

const PICKUP: &str = "3cfe1aa4b68d339da6f03322036abc63cabedeae824125cead612fd4db32f44a";

#[derive(PartialEq)]
pub(super) struct Approval {
    pub pin: Pin,
    pub sender: PathBuf,
    pub sender_hash: String,
    pub after: u64,
    pub floor: u64,
    pub scope: String,
    pub seal: String,
    pub goals: String,
    pub follow: Value,
}

fn environment() -> Result<String> {
    let mut vars = vec![];
    for key in ["HOME", "XDG_DATA_HOME"] {
        if let Some(value) = env::var_os(key) {
            ensure!(Path::new(&value).is_absolute(), "Relative environment");
            vars.push(format!(
                "\"{key}\":{}",
                serde_json::to_string(value.to_str().context("Unsupported environment")?)?
            ));
        }
    }
    vars.push(
        r#""PATH":"/usr/bin:/bin","GIT_TERMINAL_PROMPT":"0","GIT_OPTIONAL_LOCKS":"0""#.into(),
    );
    Ok(format!("{{{}}}", vars.join(",")))
}

pub(super) fn root(repo: &Repository) -> Result<PathBuf> {
    let root = &repo.root;
    ensure!(
        root == &env::current_dir()? && root.ends_with("eigin") && repo.common == root.join(".git"),
        "Wrong root"
    );
    trusted(&repo.common)?;
    for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR"] {
        ensure!(env::var_os(key).is_none(), "Git override");
    }
    let head = capture(
        Command::new("/usr/bin/git")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args([
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-common-dir",
            ]),
        8192,
    )?;
    ensure!(
        head == format!("{}\n{}\n", root.display(), repo.common.display()).as_bytes(),
        "Wrong checkout"
    );
    let branch = capture(
        Command::new("/usr/bin/git")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args(["symbolic-ref", "--no-recurse", "HEAD"]),
        256,
    )?;
    ensure!(branch == b"refs/heads/main\n", "Not main");
    let dir = root.join(".pi/mr/live-OfAjf2");
    checked(&dir, true)?;
    Ok(dir)
}

pub(in crate::watch) fn identity(
    pins: &Value,
    c: &Value,
    follow: &Value,
) -> Result<(Pin, String, String)> {
    let kind = text(c, "kind")?;
    ensure!(matches!(kind, "id" | "path"), "Unknown kind");
    let key = text(c, "pin")?;
    let mut matches = pins
        .as_object()
        .context("Missing pins")?
        .iter()
        .filter(|(pane, id)| hash(&serde_json::json!([pane, kind, id]).to_string()) == key);
    let (pane, id) = matches.next().context("No original pin")?;
    ensure!(matches.next().is_none(), "Ambiguous pin");
    let parts: [String; 3] = serde_json::from_value(id.clone())?;
    ensure!(
        parts.iter().all(|p| !p.is_empty() && p.is_ascii()) && parts[2] == c["root"],
        "Wrong identity"
    );
    ensure!(
        follow.get("opsPin").is_none_or(|p| p == id),
        "Follow pin mismatch"
    );
    let goals = hash(&format!(
        "[{}]",
        parts
            .iter()
            .map(|s| Value::from(s.as_str()).to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let pin = Pin {
        pane: pane.clone(),
        kind: kind.into(),
        pin: key.into(),
    };
    Ok((pin, id.to_string(), goals))
}

fn sender(c: &Value) -> Result<PathBuf> {
    let path = PathBuf::from(text(c, "sender")?);
    let found = env::split_paths(&env::var_os("PATH").context("Missing PATH")?)
        .map(|p| p.join("herdr"))
        .find(|p| p.is_file());
    ensure!(found.as_ref() == Some(&path), "Wrong sender");
    let canonical = path.canonicalize()?;
    fingerprint(&canonical, text(c, "sender_sha256")?, true)?;
    let installed = PathBuf::from(env::var("HOME")?)
        .join(".local/bin/weaver")
        .canonicalize()?;
    fingerprint(&installed, text(c, "installed_sha256")?, true)?;
    fingerprint(Path::new(text(c, "binary")?), PICKUP, true)?;
    Ok(canonical)
}

fn anchor(dir: &Path, follow: &Value) -> Result<String> {
    let (binding, raw) = read(dir, "follow-assignment.json")?;
    ensure!(
        binding == follow["anchor"] && binding["Revision"] == "12",
        "Wrong anchor"
    );
    let id: [String; 3] = serde_json::from_value(binding["identity"].clone())?;
    let root = Path::new(&id[2]);
    ensure!(
        root.is_absolute()
            && root.ends_with("eigin.feature-573-weaver-attention")
            && id.iter().all(|v| !v.is_empty()),
        "Invalid anchor"
    );
    text(&binding, "pane")?;
    let artifact = Path::new(text(&binding, "artifact")?);
    ensure!(
        artifact.parent() == Some(&root.join(".pi/plans")),
        "Wrong artifact"
    );
    let name = artifact
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("585-"))
        .and_then(|n| n.strip_suffix(".md"))
        .context("Wrong name")?;
    ensure!(
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
        "Wrong name"
    );
    Ok(hash(&raw))
}

fn heartbeat(repo: &Repository, dir: &Path, witness: &str) -> Result<String> {
    let h = dir.join("heartbeat-604");
    checked(&h, true)?;
    let (approval, raw) = read(&h, "approved.json")?;
    exact(&approval, "binary sha256 inbox")?;
    ensure!(approval["inbox"] == hash(witness), "Wrong enrollment");
    fingerprint(
        Path::new(text(&approval, "binary")?),
        text(&approval, "sha256")?,
        true,
    )?;
    let seal = hash(&format!("[{raw},\"{}\"]", repo.scope()));
    let (marker, _) = read(&h, "enrolled.json")?;
    ensure!(marker == serde_json::json!({"seal":seal}), "Wrong seal");
    Ok(seal)
}

pub(in crate::watch) fn inbox_scope(
    c: &Value,
    repo: &Repository,
    pin: &Pin,
    id: &str,
) -> Result<String> {
    #[cfg(test)]
    let env = if repo.fixture.is_some() {
        "{}".to_owned()
    } else {
        environment()?
    };
    #[cfg(not(test))]
    let env = environment()?;
    let settings = format!(
        r#"{{"binary":{},"sha256":"{PICKUP}","after":{},"kind":{}}}"#,
        c["binary"], c["after"], c["kind"]
    );
    let scope = format!(
        "[{},{},{env},{},{id},{settings}]",
        c["root"],
        serde_json::to_string(&repo.common)?,
        serde_json::to_string(&pin.pane)?
    );
    ensure!(scope.is_ascii(), "Unsupported witness encoding");
    Ok(hash(&scope))
}

pub(super) fn load(repo: &Repository, dir: &Path) -> Result<Approval> {
    let inbox = dir.join("inbox-603");
    checked(&inbox, true)?;
    let (c, raw) = read(&inbox, "approved.json")?;
    exact(
        &c,
        "root binary after kind pin sender sender_sha256 installed_sha256 approved_at",
    )?;
    ensure!(Path::new(text(&c, "root")?) == repo.root, "Wrong approval");
    super::ledger::timestamp(&c["approved_at"])?;
    let after = c["after"]
        .as_u64()
        .filter(|n| *n >= 12)
        .context("Wrong cutover")?;
    let (follow, _) = read(dir, "follow-state.json")?;
    let floor = follow["floor"]
        .as_u64()
        .filter(|n| *n >= after)
        .context("Wrong floor")?;
    let (pin, id, goals) = identity(&read(dir, "pins")?.0, &c, &follow)?;
    let scope = inbox_scope(&c, repo, &pin, &id)?;
    let (marker, witness) = read(&inbox, "enrolled.json")?;
    ensure!(
        marker
            == serde_json::json!({"approval":hash(&raw),"anchor":anchor(dir,&follow)?,"scope":scope}),
        "Wrong witness"
    );
    Ok(Approval {
        pin,
        scope,
        goals,
        after,
        floor,
        follow,
        sender: sender(&c)?,
        sender_hash: text(&c, "sender_sha256")?.into(),
        seal: heartbeat(repo, dir, &witness)?,
    })
}
