use crate::{
    Repository,
    discussion::plain_text,
    private,
    reply::{Book, Question},
};
use anyhow::{Context, Result, ensure};
use eigin_weaver::Snapshot;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub(super) const DUTY: &str = "self-host-585";
const LIMIT: usize = 65536;

/// Additional context for exactly one existing Inbox decision.
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Block {
    pub target: Question,
    pub why: String,
    pub recommend: String,
    pub resume: String,
}

impl Block {
    fn validate(&self) -> Result<()> {
        let t = &self.target;
        ensure!(
            t.track == "weaver"
                && t.task == DUTY
                && t.owner == "Ops"
                && t.editable()
                && t.question.starts_with("Daniel decision: "),
            "Expected an editable Weaver Ops decision"
        );
        self.validate_context()
    }

    fn validate_context(&self) -> Result<()> {
        for field in [&self.why, &self.recommend, &self.resume] {
            ensure!(
                !field.trim().is_empty()
                    && field.len() <= 1024
                    && plain_text(field)
                    && !crate::reply::private_text(field),
                "Use short, concrete plain text without paths"
            );
        }
        Ok(())
    }

    pub fn current(repo: &Repository, state: &Snapshot, book: &Book) -> Result<Option<Self>> {
        Ok(Record::load(repo)?
            .block
            .filter(|b| b.target.current(state) && !book.answered(&b.target)))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    generation: u64,
    pub block: Option<Block>,
}

impl Record {
    pub fn load(repo: &Repository) -> Result<Self> {
        let Some(dir) = repo.block_dir(false)? else {
            return Ok(Self::default());
        };
        let file = private::open_snapshot(&dir)?.context("Missing blocker state")?;
        let mut bytes = Vec::new();
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "Oversize blocker state");
        let record: Self = serde_json::from_slice(&bytes)?;
        if let Some(b) = &record.block {
            b.validate()?;
        }
        Ok(record)
    }

    pub fn id(&self, repo: &Repository) -> Result<String> {
        let bytes = serde_json::to_vec(&("weaver-block-v1", repo.scope(), self))?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    pub fn change(&mut self, repo: &Repository, block: Option<Block>) -> Result<()> {
        if let Some(b) = &block {
            b.validate()?;
        }
        self.generation = self
            .generation
            .checked_add(1)
            .context("Generation overflow")?;
        self.block = block;
        let data = serde_json::to_vec(self)?;
        ensure!(data.len() <= LIMIT, "Blocker too large");
        let dir = repo.block_dir(true)?.context("Missing blocker directory")?;
        private::replace(&dir, |f| f.write_all(&data))
    }
}
