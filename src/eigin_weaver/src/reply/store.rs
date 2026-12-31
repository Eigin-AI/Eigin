use super::Question;
use crate::{
    Repository,
    discussion::{MAX_TEXT, plain_text},
    private,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    os::unix::ffi::OsStrExt,
};

const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    pub id: String,
    pub target: Question,
    pub answer: String,
}

fn identity(repo: &Repository, target: &Question, answer: &str) -> Result<String> {
    ensure!(
        target.editable()
            && !answer.trim().is_empty()
            && answer.len() <= MAX_TEXT
            && plain_text(answer),
        "Invalid reply"
    );
    let material = serde_json::to_vec(&(
        "task-reply-v1",
        repo.common.as_os_str().as_bytes(),
        target,
        answer,
    ))?;
    Ok(format!("{:x}", Sha256::digest(material)))
}

/// Immutable replies; one answer per exact question in this repository.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Book {
    version: u8,
    #[serde(skip)]
    pub(super) acks: super::pickup::Acks,
    pub(super) replies: Vec<Reply>,
}

impl Book {
    pub fn load(repo: &Repository) -> Result<Self> {
        let Some(dir) = repo.reply_dir(false)? else {
            ensure!(
                repo.ack_dir(false)?.is_none(),
                "Missing acknowledged replies"
            );
            return Ok(Self {
                acks: Default::default(),
                version: 1,
                replies: vec![],
            });
        };
        let file = private::open_snapshot(&dir)?.context("Missing reply snapshot")?;
        let mut bytes = Vec::new();
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "Oversize reply snapshot");
        let mut book: Self = serde_json::from_slice(&bytes)?;
        ensure!(book.version == 1, "Unknown reply format");
        let mut seen = BTreeSet::new();
        for reply in &book.replies {
            ensure!(
                seen.insert(&reply.target)
                    && reply.id == identity(repo, &reply.target, &reply.answer)?,
                "Conflicting reply data"
            );
        }
        book.acks = super::pickup::Acks::load(repo, &book)?;
        Ok(book)
    }

    pub fn answered(&self, target: &Question) -> bool {
        self.replies.iter().any(|r| &r.target == target)
    }

    /// Serialize with task transitions and competing editors, without saving a duty.
    pub fn submit(repo: &Repository, target: &Question, answer: &str) -> Result<()> {
        let id = identity(repo, target, answer)?;
        repo.update(|state| {
            ensure!(target.current(state), "Question changed");
            let mut book = Self::load(repo)?;
            ensure!(!book.answered(target), "Reply already saved");
            book.replies.push(Reply {
                id,
                target: target.clone(),
                answer: answer.into(),
            });
            let bytes = serde_json::to_vec(&book)?;
            ensure!(bytes.len() <= LIMIT, "Reply store full");
            let dir = repo.reply_dir(true)?.context("Missing reply directory")?;
            private::replace(&dir, |file| file.write_all(&bytes))?;
            Ok(((), false))
        })
    }
}
