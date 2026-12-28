use crate::git;
use anyhow::{Context, Result, ensure};
use rustix::{
    fd::OwnedFd,
    fs::{self, AtFlags, Dir, FileType, Mode, OFlags, Stat},
    io::Errno,
};
use std::{ffi::CStr, path::Path};

const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const PRIVATE: &[&str] = &[
    ".git",
    ".env",
    ".cargo",
    ".ssh",
    ".npmrc",
    ".netrc",
    "credentials",
];
const SUFFIXES: &[&str] = &[
    ".py",
    ".sh",
    ".bash",
    ".zsh",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    ".p8",
    ".jks",
    ".keystore",
    ".mobileprovision",
];

/// The inspected directory and its parent stay pinned through removal.
pub(super) struct Output {
    pub(super) path: &'static str,
    pub(super) mib: f64,
    parent: OwnedFd,
    name: &'static str,
    dir: OwnedFd,
}

impl Output {
    /// Check the entire candidate before deleting anything in any target.
    pub(super) fn inspect(root: &Path, path: &'static str) -> Result<Option<Self>> {
        let (prefix, name) = path.rsplit_once('/').unwrap();
        let Some((parent, dir)) =
            open_output(root, prefix, name).with_context(|| format!("inspect {path}"))?
        else {
            return Ok(None);
        };
        git(root, &["check-ignore", "-q", "--", &format!("{path}/")])?;
        ensure!(
            git(
                root,
                &[
                    "ls-files",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "--",
                    path
                ]
            )?
            .is_empty(),
            "tracked or non-ignored files under {path}"
        );
        let info = fs::fstat(&dir)?;
        let blocks = walk(&dir, &info, name == "target", false)
            .with_context(|| format!("inspect {path}"))?;
        Ok(Some(Self {
            path,
            mib: blocks as f64 / 2048.0,
            parent,
            name,
            dir,
        }))
    }

    /// Remove entries relative to the inspected directory, never through an ancestor link.
    pub(super) fn remove(&self) -> Result<()> {
        let info = fs::fstat(&self.dir)?;
        unchanged(
            &info,
            &fs::statat(&self.parent, self.name, AtFlags::SYMLINK_NOFOLLOW)?,
        )?;
        walk(&self.dir, &info, self.name == "target", true)?;
        remove_empty(&self.parent, self.name, &info)
    }
}

fn open_output(root_path: &Path, prefix: &str, name: &str) -> Result<Option<(OwnedFd, OwnedFd)>> {
    let mut parent = fs::open(root_path, DIRECTORY, Mode::empty())?;
    let root = fs::fstat(&parent)?;
    for part in prefix.split('/') {
        let Some(child) = open_child(&parent, part, &root)? else {
            return Ok(None);
        };
        ensure!(
            matches!(
                fs::statat(&child, ".git", AtFlags::SYMLINK_NOFOLLOW),
                Err(Errno::NOENT)
            ),
            "nested checkout at {part}"
        );
        parent = child;
    }
    Ok(open_child(&parent, name, &root)?.map(|dir| (parent, dir)))
}

fn open_child(parent: &OwnedFd, name: &str, root: &Stat) -> Result<Option<OwnedFd>> {
    let fd = match fs::openat(parent, name, DIRECTORY, Mode::empty()) {
        Err(Errno::NOENT) => return Ok(None),
        result => result?,
    };
    ensure!(
        fs::fstat(&fd)?.st_dev == root.st_dev,
        "crosses filesystem: {name}"
    );
    Ok(Some(fd))
}

fn unchanged(before: &Stat, now: &Stat) -> Result<()> {
    ensure!(
        (before.st_dev, before.st_ino) == (now.st_dev, now.st_ino),
        "directory changed during cleanup"
    );
    Ok(())
}

fn remove_empty(parent: &OwnedFd, name: impl rustix::path::Arg + Copy, info: &Stat) -> Result<()> {
    unchanged(info, &fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?)?;
    fs::unlinkat(parent, name, AtFlags::REMOVEDIR)?;
    Ok(())
}

fn check_name(name: &CStr, cargo_file: bool) -> Result<()> {
    let text = name.to_string_lossy().replace(['ı', 'İ'], "i");
    let lower = unicase::UniCase::new(text).to_folded_case();
    let private = PRIVATE.contains(&lower.as_str()) || lower.starts_with(".env.");
    ensure!(
        !private && !SUFFIXES.iter().any(|s| lower.ends_with(s)),
        "protected entry {name:?}"
    );
    if cargo_file {
        ensure!(
            matches!(name.to_bytes(), b".rustc_info.json" | b"CACHEDIR.TAG"),
            "unexpected loose file {name:?}"
        );
    }
    Ok(())
}

fn walk(dir: &OwnedFd, info: &Stat, cargo_root: bool, remove: bool) -> Result<u64> {
    let mut blocks = u64::try_from(info.st_blocks)?;
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let child = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
        ensure!(child.st_dev == info.st_dev, "crosses filesystem: {name:?}");
        let kind = FileType::from_raw_mode(child.st_mode);
        check_name(name, cargo_root && kind == FileType::RegularFile)?;
        blocks += visit(dir, name, &child, kind, remove)?;
    }
    Ok(blocks)
}

fn visit(parent: &OwnedFd, name: &CStr, info: &Stat, kind: FileType, remove: bool) -> Result<u64> {
    if kind != FileType::Directory {
        if remove {
            fs::unlinkat(parent, name, AtFlags::empty())?;
        }
        return Ok(u64::try_from(info.st_blocks)?);
    }
    let dir = fs::openat(parent, name, DIRECTORY, Mode::empty())?;
    unchanged(info, &fs::fstat(&dir)?)?;
    let blocks = walk(&dir, info, false, remove)?;
    if remove {
        remove_empty(parent, name, info)?;
    }
    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_after_preflight_is_preserved() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        git(root, &["init", "-q"])?;
        std::fs::write(root.join(".gitignore"), "/tools/target/\n")?;
        let target = root.join("tools/target");
        std::fs::create_dir_all(target.join("debug"))?;
        std::fs::write(target.join("debug/original"), "keep")?;
        let output = Output::inspect(root, "tools/target")?.unwrap();
        std::fs::rename(&target, root.join("old"))?;
        std::fs::create_dir_all(target.join("debug"))?;
        let sentinel = target.join("debug/replacement");
        std::fs::write(&sentinel, "keep")?;
        assert!(output.remove().is_err());
        assert_eq!(
            std::fs::read_to_string(root.join("old/debug/original"))?,
            "keep"
        );
        assert_eq!(std::fs::read_to_string(sentinel)?, "keep");
        Ok(())
    }
}
