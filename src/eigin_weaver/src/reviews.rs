//! Repository-bound observations, independent of check-in events and deadlines.
use super::*;
use anyhow::Context;
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reviews {
    repository: String,
    observed: Vec<ReviewReceipt>,
}

/// One reported finish for an exact assignment and pinned participant.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewReceipt {
    duty: String,
    worker: [u8; 32],
    token: String,
}

impl ReviewReceipt {
    /// Duty whose assignment was sampled.
    pub fn duty(&self) -> &str {
        &self.duty
    }

    /// Opaque reference required to resolve the observation.
    pub fn token(&self) -> &str {
        &self.token
    }
}

pub(super) fn read<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Reviews>, D::Error> {
    Reviews::deserialize(input).map(Some)
}

impl Snapshot {
    /// Start a new repository's first duty with review recovery enabled.
    pub fn with_recovery(repository: &str, track: String, duty: Duty) -> Result<Self> {
        let empty = Self {
            version: 4,
            track: track.clone(),
            duties: vec![],
            reviews: Some(Reviews {
                repository: repository.into(),
                observed: vec![],
            }),
        };
        Self::record(Some(empty), track, duty)
    }

    /// Whether this selection opted in when it was created.
    pub fn recovers_reviews(&self) -> bool {
        self.reviews.is_some()
    }

    /// Reject a copied review store before reading or mutating it.
    pub fn check_repository(&self, repository: &str) -> Result<()> {
        ensure!(
            self.reviews
                .as_ref()
                .is_none_or(|r| r.repository == repository),
            "Review repository changed"
        );
        Ok(())
    }

    /// All unresolved reports, including those awaiting participant reconciliation.
    pub fn observed(&self) -> &[ReviewReceipt] {
        self.reviews.as_ref().map_or(&[], |r| &r.observed)
    }

    /// A reported finish is independent of any notice on the same wait.
    pub fn review(&self, id: &str) -> Option<&ReviewReceipt> {
        self.observed().iter().find(|r| r.duty == id)
    }

    /// Bind one candidate to the immutable wait and verified worker identity.
    pub fn candidate(&self, id: &str, worker: [u8; 32]) -> Result<ReviewReceipt> {
        let book = self.reviews.as_ref().context("Review recovery disabled")?;
        let duty = self
            .duties
            .iter()
            .find(|d| d.id == id)
            .context("Missing review duty")?;
        ensure!(
            matches!(duty.state, State::Waiting(_)),
            "Review requires a waiting duty"
        );
        let bytes = serde_json::to_vec(&(
            &book.repository,
            &self.track,
            id,
            &duty.owner,
            duty.revision(),
            &duty.next,
            &duty.state,
            worker,
        ))?;
        Ok(ReviewReceipt {
            duty: id.into(),
            worker,
            token: format!("{:x}", Sha256::digest(bytes)),
        })
    }

    /// Record once under the snapshot lock. Never overwrite conflicting evidence.
    pub fn record_review(&mut self, receipt: ReviewReceipt) -> Result<bool> {
        ensure!(
            receipt == self.candidate(&receipt.duty, receipt.worker)?,
            "Stale review"
        );
        if let Some(current) = self.review(&receipt.duty) {
            ensure!(current == &receipt, "Review participant changed");
            return Ok(false);
        }
        self.reviews
            .as_mut()
            .context("Review recovery disabled")?
            .observed
            .push(receipt);
        Ok(true)
    }

    pub(super) fn validate_reviews(&self) -> Result<()> {
        ensure!(
            self.recovers_reviews() == (self.version == 4),
            "Invalid review snapshot version"
        );
        let Some(book) = &self.reviews else {
            return Ok(());
        };
        ensure!(
            book.repository.len() == 64 && book.repository.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid repository scope"
        );
        let mut seen = HashSet::new();
        for r in &book.observed {
            ensure!(
                seen.insert(&r.duty) && *r == self.candidate(&r.duty, r.worker)?,
                "Conflicting review"
            );
        }
        Ok(())
    }

    pub(super) fn consume_review(&mut self, id: &str) {
        if let Some(book) = &mut self.reviews {
            book.observed.retain(|r| r.duty != id);
        }
    }
}
