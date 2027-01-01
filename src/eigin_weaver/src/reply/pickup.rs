//! The watcher sees references only. Only an explicit local command records receipt.
use super::{Book, Question};
use crate::{Repository, private};
use anyhow::{Context, Result, ensure};
use eigin_weaver::Snapshot;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
};

const TASK: &str = "self-host-585";
const LIMIT: usize = 4 * 1024 * 1024;

impl Question {
    pub(crate) fn decision(&self) -> bool {
        self.track == "weaver"
            && self.task == TASK
            && self.owner == "Ops"
            && self.question.starts_with("Daniel decision: ")
    }
}

/// Private companion snapshot keeps the original reply format readable.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Acks {
    ids: BTreeSet<String>,
}

impl Acks {
    pub(super) fn load(repo: &Repository, book: &Book) -> Result<Self> {
        let Some(dir) = repo.ack_dir(false)? else {
            return Ok(Self::default());
        };
        let file = private::open_snapshot(&dir)?.context("Missing acknowledgment snapshot")?;
        let mut data = Vec::new();
        file.take(LIMIT as u64 + 1).read_to_end(&mut data)?;
        ensure!(data.len() <= LIMIT, "Oversize acknowledgment snapshot");
        let acks: Self = serde_json::from_slice(&data)?;
        let mut eligible: BTreeSet<_> = book
            .replies
            .iter()
            .filter(|r| r.target.decision())
            .map(|r| &r.id)
            .collect();
        ensure!(
            acks.ids.iter().all(|id| eligible.remove(id)),
            "Unmatched acknowledgment"
        );
        Ok(acks)
    }
}

impl Book {
    pub(super) fn received(&self, id: &str) -> bool {
        self.acks.ids.contains(id)
    }

    /// Compare the answer and receipt inputs across a lock-free inventory read.
    pub(crate) fn snapshot_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&(self, &self.acks))?)
    }

    /// Exact saved answer, including replies outside automatic pickup.
    pub(crate) fn answer_id(&self, target: &Question) -> Option<&str> {
        self.replies
            .iter()
            .find(|r| &r.target == target)
            .map(|r| r.id.as_str())
    }

    pub fn acknowledged(&self, target: &Question) -> bool {
        self.replies
            .iter()
            .any(|r| &r.target == target && self.received(&r.id))
    }

    /// Show prior receipts separately so a later question never inherits an answer.
    pub fn prior_ack(&self, track: &str, task: &str, revision: u64) -> Option<u64> {
        self.replies
            .iter()
            .filter(|r| {
                r.target.track == track
                    && r.target.task == task
                    && r.target.revision < revision
                    && self.received(&r.id)
            })
            .map(|r| r.target.revision)
            .max()
    }

    pub(crate) fn reference(&self, state: &Snapshot, after: u64) -> Option<(&str, u64)> {
        self.replies
            .iter()
            .find(|r| {
                r.target.revision > after
                    && r.target.decision()
                    && r.target.current(state)
                    && !self.received(&r.id)
            })
            .map(|r| (r.id.as_str(), r.target.revision))
    }

    /// Revalidate the exact ID under the task lock, even on a duplicate ack.
    pub(super) fn acknowledge(repo: &Repository, id: String) -> Result<bool> {
        repo.update(|state| {
            let mut book = Self::load(repo)?;
            let reply = book
                .replies
                .iter()
                .find(|r| r.id == id)
                .context("Unknown reply ID")?;
            ensure!(
                reply.target.decision() && reply.target.current(state),
                "Not a current Ops decision reply"
            );
            if book.received(&id) {
                return Ok((false, false));
            }
            book.acks.ids.insert(id);
            let data = serde_json::to_vec(&book.acks)?;
            ensure!(data.len() <= LIMIT, "Acknowledgment store full");
            let dir = repo
                .ack_dir(true)?
                .context("Missing acknowledgment directory")?;
            private::replace(&dir, |file| file.write_all(&data))?;
            Ok((true, false))
        })
    }
}
