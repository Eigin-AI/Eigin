use crate::private;
use anyhow::{Context, Result, ensure};
use eigin_weaver::{Duty, Snapshot, validate_id};
use rustix::fs::{Mode, OFlags, openat};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::File,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone)]
pub struct Repository {
    pub common: PathBuf,
    pub(crate) root: PathBuf,
    key: String,
    #[cfg(test)]
    pub(crate) fixture: Option<PathBuf>,
}

fn git_path(flag: &str) -> Result<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", flag])
        .output()?;
    ensure!(
        out.status.success(),
        "cannot locate Git repository: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = out.stdout.strip_suffix(b"\n").context("missing Git path")?;
    let path = Path::new(std::ffi::OsStr::from_bytes(bytes));
    ensure!(path.is_absolute(), "expected absolute Git path");
    Ok(path.canonicalize()?)
}

fn data_root() -> Result<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").context("HOME required")?);
    ensure!(home.is_absolute(), "expected absolute HOME");
    #[cfg(target_os = "macos")]
    let root = home.join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let root = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    Ok(root)
}

fn directory(root: &Path, components: &[&str]) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let mut dir = File::open(root)?;
    for &component in components {
        dir = File::from(openat(
            &dir,
            component,
            flags | OFlags::DIRECTORY,
            Mode::empty(),
        )?);
    }
    Ok(dir)
}

fn document(dir: File, name: &Path) -> Result<String> {
    const LIMIT: u64 = 256 * 1024;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(openat(&dir, name, flags, Mode::empty())?);
    ensure!(
        file.metadata()?.is_file(),
        "expected a regular track document"
    );
    let mut source = String::new();
    file.take(LIMIT + 1).read_to_string(&mut source)?;
    ensure!(
        source.len() as u64 <= LIMIT,
        "track document exceeds 256 KiB"
    );
    Ok(source)
}

#[derive(Deserialize)]
struct Header {
    archived: bool,
    milestones: Vec<String>,
}

impl Repository {
    #[cfg(test)]
    pub(crate) fn isolated(root: PathBuf, data: PathBuf) -> Self {
        let mut repo = Self::at(root.clone(), root.join(".git"));
        repo.fixture = Some(data);
        repo
    }

    fn data_root(&self) -> Result<PathBuf> {
        #[cfg(test)]
        if let Some(path) = &self.fixture {
            return Ok(path.clone());
        }
        data_root()
    }

    pub fn discover() -> Result<Self> {
        let common = git_path("--git-common-dir")?;
        Ok(Self::at(git_path("--show-toplevel")?, common))
    }

    /// Build the expected main layout for the observer's independent Git check.
    pub(crate) fn watch_root() -> Result<Self> {
        let root = env::current_dir()?.canonicalize()?;
        let common = root.join(".git");
        Ok(Self::at(root, common))
    }

    fn at(root: PathBuf, common: PathBuf) -> Self {
        let key = Sha256::digest(common.as_os_str().as_bytes());
        Self {
            root,
            common,
            #[cfg(test)]
            fixture: None,
            key: format!("{key:x}"),
        }
    }

    pub fn check_track(&self, id: &str) -> Result<()> {
        self.track(id).map(|_| ())
    }

    /// Resolve operator input outside the checkout and its Git metadata.
    pub fn operator_file(&self, path: &Path) -> Result<PathBuf> {
        let parent = path.parent().context("missing bindings directory")?;
        let dir = env::current_dir()?.join(parent).canonicalize()?;
        ensure!(
            !dir.starts_with(&self.root) && !dir.starts_with(&self.common),
            "keep bindings outside the checkout"
        );
        Ok(dir.join(path.file_name().context("missing bindings filename")?))
    }

    /// List candidate track IDs without following directory symlinks.
    pub fn track_ids(&self) -> Result<Vec<String>> {
        let dir = directory(&self.root, &[".weaver", "tracks"])?;
        let mut ids = Vec::new();
        for entry in rustix::fs::Dir::read_from(dir)? {
            let entry = entry?;
            if let Ok(id) = entry.file_name().to_str()
                && validate_id(id).is_ok()
            {
                ids.push(id.to_owned());
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Read a bounded milestone document relative to its track.
    pub fn milestone(&self, id: &str, name: &str) -> Result<String> {
        validate_id(id)?;
        validate_id(name)?;
        let dir = directory(&self.root, &[".weaver", "tracks", id, "milestones"])?;
        document(dir, Path::new(&format!("{name}.md")))
    }

    /// Read an active track and its ordered, validated milestone IDs.
    pub fn track(&self, id: &str) -> Result<(String, Vec<String>)> {
        Self::track_at(&self.root, id)
    }

    pub(crate) fn track_at(root: &Path, id: &str) -> Result<(String, Vec<String>)> {
        validate_id(id)?;
        let dir = directory(root, &[".weaver", "tracks", id])?;
        let source = document(dir, Path::new("README.md")).context("cannot read track overview")?;
        let mut lines = source.lines();
        ensure!(lines.next() == Some("---"), "missing track header");
        let mut yaml = String::new();
        loop {
            let line = lines.next().context("unterminated track header")?;
            if line == "---" {
                break;
            }
            yaml.push_str(line);
            yaml.push('\n');
        }
        let header: Header = serde_yaml_ng::from_str(&yaml)?;
        ensure!(!header.archived, "archived track");
        for milestone in &header.milestones {
            validate_id(milestone)?;
        }
        Ok((source, header.milestones))
    }

    pub(crate) fn weaver_findings(root: &Path) -> Result<String> {
        let dir = directory(root, &[".weaver", "tracks", "weaver"])?;
        document(dir, Path::new("findings.md"))
    }

    /// Keep the Inbox prototype separate from duty snapshots and other reply formats.
    pub(crate) fn reply_dir(&self, create: bool) -> Result<Option<File>> {
        private::directory(
            &self.data_root()?,
            &format!("{}-inbox-replies-v1", self.key),
            create,
        )
    }

    /// Repository-local receipts, independent of both watcher and reply snapshots.
    pub(crate) fn ack_dir(&self, create: bool) -> Result<Option<File>> {
        private::directory(
            &self.data_root()?,
            &format!("{}-inbox-acks-v1", self.key),
            create,
        )
    }

    /// Keep private data outside the checkout and its Git metadata.
    fn private_root(&self) -> Result<PathBuf> {
        let root = self.data_root()?;
        let existing = root
            .ancestors()
            .find(|p| p.exists())
            .context("Missing data root")?
            .canonicalize()?;
        ensure!(
            !existing.starts_with(&self.root) && !existing.starts_with(&self.common),
            "Unsafe private data root"
        );
        Ok(root)
    }

    /// Serialize creation and replacement independently of all duty and Inbox locks.
    pub(crate) fn outbox_lock(&self, create: bool) -> Result<File> {
        let dir = private::directory(
            &self.private_root()?,
            &format!("{}-feedback-lock-v1", self.key),
            create,
        )?
        .context("Missing Outbox lock")?;
        private::lock(&dir)
    }

    /// Keep each track's private feedback in a separate journal.
    pub(crate) fn outbox_dir(&self, track: &str, create: bool) -> Result<Option<File>> {
        let key = Sha256::digest(track.as_bytes());
        private::directory(
            &self.private_root()?,
            &format!("{}-outbox-v1-{key:x}", self.key),
            create,
        )
    }

    pub(crate) fn discussion_dir(&self, create: bool) -> Result<Option<File>> {
        private::directory(
            &self.data_root()?,
            &format!("{}-discussion-weaver", self.key),
            create,
        )
    }

    /// Open the existing private workspace without provisioning it.
    pub(crate) fn workspace(&self) -> Result<Option<File>> {
        private::directory(&self.private_root()?, &self.key, false)
    }

    /// Private dashboard inputs alongside this repository's local tasks.
    pub(crate) fn dashboard_dir(&self) -> Result<PathBuf> {
        let root = self.private_root()?;
        private::directory(&root, &self.key, true)?.context("missing dashboard directory")?;
        Ok(root.join("Eigin/Weaver").join(&self.key))
    }

    /// Stable local repository identity shared by linked worktrees.
    pub(crate) fn scope(&self) -> &str {
        &self.key
    }

    pub(crate) fn block_dir(&self, create: bool) -> Result<Option<File>> {
        private::directory(
            &self.data_root()?,
            &format!("{}-weaver-block-v1", self.key),
            create,
        )
    }

    pub fn load(&self) -> Result<Option<Snapshot>> {
        let Some(dir) = private::directory(&self.data_root()?, &self.key, false)? else {
            return Ok(None);
        };
        self.load_scoped(&dir)
    }

    fn load_scoped(&self, dir: &File) -> Result<Option<Snapshot>> {
        let state = private::load(dir)?;
        if let Some(s) = &state {
            s.check_repository(self.scope())?;
        }
        Ok(state)
    }

    /// Re-read under lock and publish results only after a successful replacement.
    pub fn update<T>(&self, apply: impl FnOnce(&mut Snapshot) -> Result<(T, bool)>) -> Result<T> {
        let dir = private::directory(&self.data_root()?, &self.key, false)?
            .context("no selected track")?;
        let _lock = private::lock(&dir)?;
        let mut state = self.load_scoped(&dir)?.context("no selected track")?;
        self.check_track(&state.track)?;
        let (result, changed) = apply(&mut state)?;
        if changed {
            state.validate()?;
            private::save(&dir, &state)?;
        }
        Ok(result)
    }

    pub fn record(&self, track: String, duty: Duty, recover: bool) -> Result<()> {
        self.check_track(&track)?;
        let dir = private::directory(&self.data_root()?, &self.key, true)?
            .context("missing private state directory")?;
        let _lock = private::lock(&dir)?;
        let previous = self.load_scoped(&dir)?;
        let state = if recover {
            ensure!(
                previous.is_none(),
                "--recover-reviews requires a new task store"
            );
            Snapshot::with_recovery(self.scope(), track, duty)?
        } else {
            Snapshot::record(previous, track, duty)?
        };
        private::save(&dir, &state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn milestone_reads_stay_inside_the_track() {
        let root = tempfile::tempdir().unwrap();
        let repo = Repository {
            common: root.path().canonicalize().unwrap(),
            root: root.path().canonicalize().unwrap(),
            fixture: None,
            key: "fixture".into(),
        };
        let dir = root.path().join(".weaver/tracks/a/milestones");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("first.md"), "first").unwrap();
        assert_eq!(repo.milestone("a", "first").unwrap(), "first");
        assert!(repo.milestone("a", "../first").is_err());
        symlink(dir.join("first.md"), dir.join("second.md")).unwrap();
        assert!(repo.milestone("a", "second").is_err());
        symlink(dir.parent().unwrap(), root.path().join(".weaver/tracks/b")).unwrap();
        assert!(repo.milestone("b", "first").is_err());
        let external = tempfile::tempdir().unwrap();
        let alias = external.path().join("alias");
        symlink(&dir, &alias).unwrap();
        assert!(repo.operator_file(&alias.join("pins")).is_err());
        assert!(repo.operator_file(&dir.join("pins")).is_err());
        assert!(repo.operator_file(&external.path().join("pins")).is_ok());
    }
}
