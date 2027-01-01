//! Keep all snapshot operations relative to a verified directory descriptor.
use anyhow::{Context, Result, ensure};
use eigin_weaver::Snapshot;
use rustix::{
    fs::{AtFlags, Mode, OFlags, mkdirat, openat, renameat, unlinkat},
    io::Errno,
    process::geteuid,
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
};

const SNAPSHOT: &str = "state.json";
const LOCK: &str = "state.lock";
const SAFE: OFlags = OFlags::NOFOLLOW
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK);

#[derive(PartialEq)]
enum Entry {
    Directory,
    Snapshot,
    Writable,
}

fn verify(file: &File, entry: Entry) -> Result<()> {
    let mode = if entry == Entry::Directory {
        0o700
    } else {
        0o600
    };
    let meta = file.metadata()?;
    ensure!(meta.uid() == geteuid().as_raw(), "unexpected owner");
    ensure!(
        meta.mode() & 0o7777 == mode,
        "expected permissions {mode:04o}"
    );
    if entry != Entry::Directory {
        // Replacement can unlink an already-open reader's complete snapshot.
        let replaced = entry == Entry::Snapshot && meta.nlink() == 0;
        ensure!(
            meta.is_file() && (meta.nlink() == 1 || replaced),
            "expected a regular file with one link"
        );
    }
    Ok(())
}

fn child(parent: &File, name: &std::ffi::OsStr, create: bool) -> Result<Option<File>> {
    if create {
        match mkdirat(parent, name, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => (),
            Err(e) => return Err(e.into()),
        }
    }
    match openat(
        parent,
        name,
        SAFE | OFlags::DIRECTORY | OFlags::RDONLY,
        Mode::empty(),
    ) {
        Ok(fd) => Ok(Some(File::from(fd))),
        Err(Errno::NOENT) if !create => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn directory(base: &Path, key: &str, create: bool) -> Result<Option<File>> {
    // The platform data root is shared; only Weaver and the repository are private.
    if create {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(base)?;
    }
    let mut parent = match File::open(base) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !create => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    for name in ["Eigin", "Weaver", key] {
        let Some(dir) = child(&parent, name.as_ref(), create)
            .with_context(|| format!("cannot open private state directory {name:?}"))?
        else {
            return Ok(None);
        };
        if name != "Eigin" {
            verify(&dir, Entry::Directory)
                .with_context(|| format!("unsafe private state directory {name:?}"))?;
        }
        parent = dir;
    }
    Ok(Some(parent))
}

pub fn load(dir: &File) -> Result<Option<Snapshot>> {
    open_snapshot(dir)?.map(read_snapshot).transpose()
}

pub(crate) fn open_snapshot(dir: &File) -> Result<Option<File>> {
    open_input(dir, SNAPSHOT)
}

/// Read an existing private file relative to a verified directory.
pub(crate) fn open_input(dir: &File, name: &str) -> Result<Option<File>> {
    let file = match openat(dir, name, SAFE | OFlags::RDONLY, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(Errno::NOENT) => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("cannot open private {name}")),
    };
    verify(&file, Entry::Snapshot).with_context(|| format!("unsafe private {name}"))?;
    Ok(Some(file))
}

fn read_snapshot(mut file: File) -> Result<Snapshot> {
    verify(&file, Entry::Snapshot).context("unsafe private state.json")?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let state: Snapshot = serde_json::from_slice(&bytes).context("invalid Weaver snapshot")?;
    state.validate()?;
    Ok(state)
}

pub fn lock(dir: &File) -> Result<File> {
    // Concurrent nonexclusive creates can return ENOENT on macOS.
    let flags = SAFE | OFlags::RDWR;
    let created = openat(
        dir,
        LOCK,
        flags | OFlags::CREATE | OFlags::EXCL,
        Mode::RUSR | Mode::WUSR,
    );
    let fd = match created {
        Err(Errno::EXIST) => openat(dir, LOCK, flags, Mode::empty()),
        result => result,
    };
    let file = File::from(fd.context("cannot open private state.lock")?);
    verify(&file, Entry::Writable).context("unsafe private state.lock")?;
    file.lock()?;
    Ok(file)
}

pub fn save(dir: &File, state: &Snapshot) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(state)?;
    replace(dir, |file| file.write_all(&bytes))
}

pub(crate) fn replace(
    dir: &File,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> Result<()> {
    replace_named(dir, SNAPSHOT, write)
}

/// Publish one of the fixed snapshots inside an already verified private directory.
pub(crate) fn replace_named(
    dir: &File,
    target: &str,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> Result<()> {
    ensure!(
        matches!(
            target,
            SNAPSHOT
                | "follow-state.json"
                | "follow-health.json"
                | "inbox-603.json"
                | "delivery.json"
        ),
        "Invalid snapshot"
    );
    let name = format!(
        ".state.{}.{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    );
    let mut tmp = File::from(openat(
        dir,
        name.as_str(),
        SAFE | OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY,
        Mode::RUSR | Mode::WUSR,
    )?);
    let commit = || -> Result<()> {
        verify(&tmp, Entry::Writable).context("unsafe private temporary snapshot")?;
        write(&mut tmp)?;
        tmp.sync_all()?;
        renameat(dir, name.as_str(), dir, target)?;
        Ok(())
    };
    if let Err(e) = commit() {
        let _ = unlinkat(dir, name.as_str(), AtFlags::empty());
        return Err(e);
    }
    dir.sync_all()
        .context("commit uncertain; check status before retrying")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_keeps_complete_snapshot_across_atomic_replacement() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = File::open(tmp.path()).unwrap();
        let bytes = br#"{"version":1,"track":"weaver","duties":[{"id":"review","owner":"Ops","next":"Read","state":"active","attempts":"unknown","delivery":"unknown"}]}"#;
        replace(&dir, |file| file.write_all(bytes)).unwrap();
        let path = tmp.path().join(SNAPSHOT);
        let reader = File::open(&path).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| replace(&dir, |file| file.write_all(bytes)).unwrap());
        });
        assert_eq!(read_snapshot(reader).unwrap().duties[0].id, "review");
        fs::hard_link(path, tmp.path().join("alias")).unwrap();
        assert!(load(&dir).is_err());
    }

    #[test]
    fn simultaneous_first_writers_lock_the_same_inode() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = File::open(tmp.path()).unwrap();
        let start = std::sync::Barrier::new(2);
        let acquire = || {
            start.wait();
            lock(&dir).unwrap().metadata().unwrap().ino()
        };
        std::thread::scope(|scope| {
            let first = scope.spawn(acquire);
            let second = acquire();
            assert_eq!(first.join().unwrap(), second);
        });
    }

    #[test]
    fn interrupted_write_keeps_previous_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = File::open(tmp.path()).unwrap();
        replace(&dir, |file| file.write_all(b"previous")).unwrap();
        let result = replace(&dir, |file| {
            file.write_all(b"partial")?;
            Err(std::io::Error::other("interrupted"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read(tmp.path().join(SNAPSHOT)).unwrap(), b"previous");
    }
}
