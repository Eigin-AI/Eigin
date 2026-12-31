//! Shared watcher lock and private recording state. Never create or repair enrollment.
use crate::private;
use anyhow::{Result, ensure};
use rustix::fs::{Mode, OFlags, open};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const LIMIT: usize = 131072;

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn checked(path: &Path, dir: bool) -> Result<File> {
    ensure!(
        path.is_absolute() && path.canonicalize()? == path,
        "Expected canonical path"
    );
    let file = File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let meta = file.metadata()?;
    ensure!(
        meta.uid() == rustix::process::geteuid().as_raw(),
        "Wrong owner"
    );
    let mode = meta.mode() & 0o7777;
    if dir {
        ensure!(meta.is_dir() && mode == 0o700, "Private directory required");
    } else {
        ensure!(
            meta.is_file() && mode == 0o600 && meta.nlink() == 1,
            "Private file required"
        );
    }
    Ok(file)
}

/// Keep the same open file description for the owner's lifetime.
pub(super) struct Lease {
    root: PathBuf,
    lock: File,
}

impl Lease {
    pub fn acquire(root: PathBuf) -> Result<Self> {
        checked(&root, true)?;
        let lock = checked(&root.join("follow.lock"), false)?;
        lock.try_lock()
            .map_err(|_| anyhow::anyhow!("follow.lock unavailable; no second watcher"))?;
        let lease = Self { root, lock };
        lease.verify()?;
        Ok(lease)
    }

    pub fn verify(&self) -> Result<&Path> {
        checked(&self.root, true)?;
        let current = checked(&self.root.join("follow.lock"), false)?.metadata()?;
        let held = self.lock.metadata()?;
        ensure!(
            (current.dev(), current.ino()) == (held.dev(), held.ino()),
            "Watcher lock changed"
        );
        Ok(&self.root)
    }
}

pub(super) struct Store {
    root: PathBuf,
    lease: Lease,
    directory: File,
}

impl Store {
    pub fn acquire(root: PathBuf) -> Result<Self> {
        let lease = Lease::acquire(root)?;
        let root = lease.verify()?.join("recording-606");
        let directory = checked(&root, true)?;
        Ok(Self {
            root,
            lease,
            directory,
        })
    }

    pub fn verify(&self) -> Result<()> {
        self.lease.verify()?;
        let current = checked(&self.root, true)?.metadata()?;
        let original = self.directory.metadata()?;
        ensure!(
            (current.dev(), current.ino()) == (original.dev(), original.ino()),
            "Recording directory changed"
        );
        Ok(())
    }

    pub fn load<T: DeserializeOwned>(&self, name: &str) -> Result<(T, String)> {
        self.verify()?;
        let mut bytes = Vec::new();
        checked(&self.root.join(name), false)?
            .take((LIMIT + 1) as u64)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "Observation exceeds limit");
        Ok((serde_json::from_slice(&bytes)?, digest(&bytes)))
    }

    pub fn publish(&self, dir: &str, value: &impl Serialize) -> Result<()> {
        self.publish_named(dir, "state.json", value)
    }

    pub fn publish_named(&self, dir: &str, name: &str, value: &impl Serialize) -> Result<()> {
        self.verify()?;
        let folder = checked(&self.root.join(dir), true)?;
        let bytes = serde_json::to_vec(value)?;
        ensure!(bytes.len() <= LIMIT, "Recording limit reached");
        private::replace_named(&folder, name, |f| f.write_all(&bytes))
    }
}
