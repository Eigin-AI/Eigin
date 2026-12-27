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

pub struct Repository {
    pub common: PathBuf,
    root: PathBuf,
    key: String,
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

fn overview(root: &Path, id: &str) -> Result<String> {
    const LIMIT: u64 = 256 * 1024;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let mut dir = File::open(root)?;
    for component in [".weaver", "tracks", id] {
        dir = File::from(openat(
            &dir,
            component,
            flags | OFlags::DIRECTORY,
            Mode::empty(),
        )?);
    }
    let file = File::from(openat(&dir, "README.md", flags, Mode::empty())?);
    ensure!(
        file.metadata()?.is_file(),
        "expected a regular track overview"
    );
    let mut source = String::new();
    file.take(LIMIT + 1).read_to_string(&mut source)?;
    ensure!(
        source.len() as u64 <= LIMIT,
        "track overview exceeds 256 KiB"
    );
    Ok(source)
}

#[derive(Deserialize)]
struct Header {
    archived: bool,
    milestones: Vec<String>,
}

impl Repository {
    pub fn discover() -> Result<Self> {
        let common = git_path("--git-common-dir")?;
        let key = Sha256::digest(common.as_os_str().as_bytes());
        Ok(Self {
            common,
            root: git_path("--show-toplevel")?,
            key: format!("{key:x}"),
        })
    }

    pub fn check_track(&self, id: &str) -> Result<()> {
        validate_id(id)?;
        let source = overview(&self.root, id).context("cannot read track overview")?;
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
        for milestone in header.milestones {
            validate_id(&milestone)?;
        }
        Ok(())
    }

    pub fn load(&self) -> Result<Option<Snapshot>> {
        let Some(dir) = private::directory(&data_root()?, &self.key, false)? else {
            return Ok(None);
        };
        private::load(&dir)
    }

    /// Re-read under lock and publish results only after a successful replacement.
    pub fn update<T>(&self, apply: impl FnOnce(&mut Snapshot) -> Result<(T, bool)>) -> Result<T> {
        let dir =
            private::directory(&data_root()?, &self.key, false)?.context("no selected track")?;
        let _lock = private::lock(&dir)?;
        let mut state = private::load(&dir)?.context("no selected track")?;
        self.check_track(&state.track)?;
        let (result, changed) = apply(&mut state)?;
        if changed {
            state.validate()?;
            private::save(&dir, &state)?;
        }
        Ok(result)
    }

    pub fn record(&self, track: String, duty: Duty) -> Result<()> {
        self.check_track(&track)?;
        let dir = private::directory(&data_root()?, &self.key, true)?
            .context("missing private state directory")?;
        let _lock = private::lock(&dir)?;
        let state = Snapshot::record(private::load(&dir)?, track, duty)?;
        private::save(&dir, &state)
    }
}
