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
    publish(dir, target, write, || Ok(None)).map(drop)
}

/// Existing recording snapshots that must stay pinned across publication.
pub(crate) enum RecordingFile {
    Witness,
    Heartbeat,
    Inbox,
    Goals,
}

/// Return the descriptor that was synced and renamed, even if its path later changes.
pub(crate) fn replace_recording(
    dir: &File,
    target: RecordingFile,
    bytes: &[u8],
    check: impl FnOnce() -> Result<()>,
) -> Result<File> {
    let target = match target {
        RecordingFile::Witness => SNAPSHOT,
        RecordingFile::Heartbeat => "delivery.json",
        RecordingFile::Inbox => "inbox-603.json",
        RecordingFile::Goals => "goals-wake.json",
    };
    publish(
        dir,
        target,
        |file| file.write_all(bytes),
        || {
            let previous = open_input(dir, target)?.context("Missing recording evidence")?;
            check()?;
            Ok(Some(previous))
        },
    )
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn exchange(dir: &File, name: &str, target: &str) -> Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    renameat_with(dir, name, dir, target, RenameFlags::EXCHANGE)?;
    Ok(())
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
fn exchange(_: &File, _: &str, _: &str) -> Result<()> {
    anyhow::bail!("Atomic recording exchange unavailable")
}

fn identifies(dir: &File, name: &str, expected: &File) -> Result<bool> {
    let actual = rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let held = rustix::fs::fstat(expected)?;
    Ok((actual.st_dev, actual.st_ino) == (held.st_dev, held.st_ino))
}

// Exchange keeps the displaced inode available for validation before it can be unlinked.
fn exchange_recording(
    dir: &File,
    name: &str,
    target: &str,
    (previous, published): (&File, &File),
) -> Result<()> {
    exchange(dir, name, target)?;
    // Retain the displaced file if another writer also changed the destination.
    ensure!(
        identifies(dir, target, published)?,
        "Concurrent publication; reconcile both files"
    );
    if !identifies(dir, name, previous)? {
        exchange(dir, name, target)?;
        if identifies(dir, name, published)? {
            unlinkat(dir, name, AtFlags::empty())?;
        }
        dir.sync_all()?;
        anyhow::bail!("Recording evidence replaced during publication");
    }
    unlinkat(dir, name, AtFlags::empty())?;
    Ok(())
}

fn publish(
    dir: &File,
    target: &str,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
    check: impl FnOnce() -> Result<Option<File>>,
) -> Result<File> {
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
    let prepare = || -> Result<Option<File>> {
        verify(&tmp, Entry::Writable).context("unsafe private temporary snapshot")?;
        write(&mut tmp)?;
        tmp.sync_all()?;
        check()
    };
    let result = prepare().and_then(|previous| match previous {
        Some(old) => exchange_recording(dir, &name, target, (&old, &tmp)),
        None => Ok(renameat(dir, name.as_str(), dir, target)?),
    });
    if let Err(e) = result {
        if identifies(dir, &name, &tmp).unwrap_or(false) {
            let _ = unlinkat(dir, name.as_str(), AtFlags::empty());
        }
        return Err(e);
    }
    dir.sync_all()
        .context("commit uncertain; check status before retrying")?;
    Ok(tmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchange_refuses_a_replacement_after_the_final_check() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir()?;
        let dir = File::open(root.path())?;
        for (target, name) in [
            (RecordingFile::Witness, SNAPSHOT),
            (RecordingFile::Heartbeat, "delivery.json"),
            (RecordingFile::Inbox, "inbox-603.json"),
            (RecordingFile::Goals, "goals-wake.json"),
        ] {
            let path = root.path().join(name);
            let other = root.path().join("replacement");
            fs::write(&path, b"original")?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
            fs::write(&other, b"concurrent")?;
            let expected = other.metadata()?.ino();
            let result = replace_recording(&dir, target, b"recording", || {
                fs::rename(&other, &path)?;
                Ok(())
            });
            assert_eq!(
                result.unwrap_err().to_string(),
                "Recording evidence replaced during publication"
            );
            assert_eq!(path.metadata()?.ino(), expected);
            assert_eq!(fs::read(path)?, b"concurrent");
        }
        Ok(())
    }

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
