//! The outbox and the request share one atomic write and a discussion-only lock.
use super::{
    Discussion, Status,
    text::{MAX_ACKNOWLEDGMENT, MAX_TEXT},
};
use crate::{Repository, private};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::PathBuf,
};

const MAX_FILE: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    schema: u8,
    pub(super) origin: PathBuf,
    pub(super) thread: Discussion,
}

impl Record {
    fn load(dir: &File) -> Result<Option<Self>> {
        let Some(file) = private::open_snapshot(dir)? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= MAX_FILE,
            "Discussion exceeds local limit"
        );
        let record: Self = serde_json::from_slice(&bytes)?;
        record.validate()?;
        Ok(Some(record))
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == 1 && self.origin.is_absolute() && self.thread.current.is_some(),
            "Invalid discussion"
        );
        self.thread.validate()
    }

    fn save(&self, dir: &File) -> Result<()> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        // Quotes and backslashes can double each field; allow for JSON keys and status changes.
        let reserve = if self
            .thread
            .latest()
            .is_some_and(|r| r.status == Status::Queued)
        {
            (3 * MAX_TEXT + MAX_ACKNOWLEDGMENT) * 2 + 64
        } else {
            0
        };
        ensure!(
            (bytes.len() + reserve) as u64 <= MAX_FILE,
            "Discussion full; no change saved"
        );
        private::replace(dir, |file| file.write_all(&bytes))
    }
}

/// Lock, apply one transition and atomically save the validated record.
pub(super) fn change<T>(
    repo: &Repository,
    create: bool,
    apply: impl FnOnce(&mut Record) -> Result<T>,
) -> Result<T> {
    let dir = repo.discussion_dir(create)?.context("No discussion")?;
    let _lock = private::lock(&dir)?;
    let mut record = match Record::load(&dir)? {
        Some(record) => record,
        None if create => Record {
            schema: 1,
            origin: repo.root.clone(),
            thread: Discussion::default(),
        },
        None => anyhow::bail!("No discussion"),
    };
    let result = apply(&mut record)?;
    record.save(&dir)?;
    Ok(result)
}

impl Discussion {
    /// Read the local discussion without creating storage.
    pub fn load(repo: &Repository) -> Result<Self> {
        let Some(dir) = repo.discussion_dir(false)? else {
            return Ok(Self::default());
        };
        Ok(Record::load(&dir)?.map(|r| r.thread).unwrap_or_default())
    }
}
