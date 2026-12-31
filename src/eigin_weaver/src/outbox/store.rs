//! Append immutable messages and acknowledge exact IDs under a private Outbox lock.
use crate::{
    Repository,
    discussion::{MAX_TEXT, plain_text},
    private,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
};

const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Message {
    pub id: String,
    nonce: [u8; 16],
    pub text: String,
    pub acknowledged: bool,
}

impl Message {
    /// A new composition gets a distinct identity even if the wording is repeated.
    pub fn new(repo: &Repository, track: &str, text: &str) -> Result<Self> {
        let mut nonce = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let mut message = Self {
            id: String::new(),
            nonce,
            text: text.into(),
            acknowledged: false,
        };
        message.id = message.identity(repo, track)?;
        Ok(message)
    }

    fn identity(&self, repo: &Repository, track: &str) -> Result<String> {
        ensure!(
            !self.text.trim().is_empty() && self.text.len() <= MAX_TEXT && plain_text(&self.text),
            "Invalid feedback"
        );
        let bytes =
            serde_json::to_vec(&("outbox-v1", repo.scope(), track, self.nonce, &self.text))?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Book {
    version: u8,
    track: String,
    pub messages: Vec<Message>,
}

impl Book {
    /// Read only this repository and track. Empty browsing creates no files.
    pub fn load(repo: &Repository, track: &str) -> Result<Self> {
        repo.check_track(track)?;
        let Some(dir) = repo.outbox_dir(track, false)? else {
            return Ok(Self::empty(track));
        };
        Self::read(repo, track, &dir)?.context("Missing Outbox snapshot")
    }

    fn empty(track: &str) -> Self {
        Self {
            version: 1,
            track: track.into(),
            messages: Vec::new(),
        }
    }

    fn read(repo: &Repository, track: &str, dir: &File) -> Result<Option<Self>> {
        let Some(file) = private::open_snapshot(dir)? else {
            return Ok(None);
        };
        let mut bytes = vec![];
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "Outbox too large");
        let book: Self = serde_json::from_slice(&bytes)?;
        ensure!(book.track == track && book.version == 1, "Wrong Outbox");
        let mut ids = HashSet::new();
        for m in &book.messages {
            ensure!(
                ids.insert(&m.id) && m.id == m.identity(repo, track)?,
                "Invalid Outbox message"
            );
        }
        Ok(Some(book))
    }

    fn save(&self, dir: &File) -> Result<()> {
        let bytes = serde_json::to_vec(self)?;
        ensure!(bytes.len() <= LIMIT, "Outbox full");
        private::replace(dir, |file| file.write_all(&bytes))
    }

    /// Re-read under lock so independent composers cannot overwrite each other.
    pub fn queue(repo: &Repository, track: &str, message: &Message) -> Result<Self> {
        ensure!(
            message.id == message.identity(repo, track)? && !message.acknowledged,
            "Changed feedback"
        );
        repo.check_track(track)?;
        let _lock = repo.outbox_lock(true)?;
        let mut book = Self::load(repo, track)?;
        if !book.messages.iter().any(|m| m.id == message.id) {
            book.messages.push(message.clone());
            let dir = repo.outbox_dir(track, true)?.context("No Outbox")?;
            book.save(&dir)?;
        }
        Ok(book)
    }

    /// A receipt never removes the message or advances any other state.
    pub(super) fn ack(repo: &Repository, track: &str, id: &str) -> Result<bool> {
        repo.check_track(track)?;
        let _lock = repo.outbox_lock(false)?;
        repo.check_track(track)?;
        let dir = repo.outbox_dir(track, false)?.context("No Outbox")?;
        let mut book = Self::read(repo, track, &dir)?.context("Missing Outbox")?;
        let message = book
            .messages
            .iter_mut()
            .find(|m| m.id == id)
            .context("Unknown reference")?;
        if message.acknowledged {
            return Ok(false);
        }
        message.acknowledged = true;
        book.save(&dir)?;
        Ok(true)
    }
}
