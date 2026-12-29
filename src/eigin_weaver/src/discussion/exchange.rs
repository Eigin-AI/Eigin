//! Apply viewer and Ops transitions against the locked discussion.
use super::{
    Discussion, Round, Source, Status,
    store::{Record, change},
    text::check_text,
    thread::Proposal,
};
use crate::Repository;
use anyhow::{Context, Result, ensure};

impl Record {
    fn verify_source(&self, source: &Source) -> Result<()> {
        ensure!(
            &Source::read(&self.origin)? == source,
            "Source changed; review and resubmit"
        );
        Ok(())
    }
}

impl Discussion {
    /// Queue feedback only against the source and round the viewer saw.
    pub fn send(
        repo: &Repository,
        source: &Source,
        expected: Option<&Round>,
        feedback: &str,
    ) -> Result<()> {
        check_text(feedback)?;
        change(repo, true, |record| {
            ensure!(
                &Source::read(&repo.root)? == source,
                "Source changed; review and resubmit"
            );
            let thread = &mut record.thread;
            ensure!(
                thread.latest() == expected,
                "Discussion changed; review before sending"
            );
            ensure!(
                record.origin == repo.root
                    || thread.latest().is_none_or(|r| r.status == Status::Accepted),
                "Active request: use checkout {}",
                record.origin.display()
            );
            let (base, base_version) = thread.baseline(source);
            if let Some(old) = thread.current.take() {
                thread.history.push(old);
            }
            let version = thread.history.len() as u64 + 1;
            let time = chrono::Utc::now()
                .timestamp_nanos_opt()
                .context("Clock unavailable")?;
            let request = format!("w{version}-{time}-{}", std::process::id());
            thread.current = Some(Round {
                request,
                version,
                status: Status::Queued,
                feedback: feedback.into(),
                source: source.clone(),
                base,
                base_version,
                proposal: None,
            });
            record.origin = repo.root.clone();
            Ok(())
        })
    }

    /// Accept the exact proposal reviewed in the viewer.
    pub fn accept(repo: &Repository, shown: &Round) -> Result<()> {
        change(repo, false, |record| {
            ensure!(
                shown.status == Status::Proposed && record.thread.latest() == Some(shown),
                "Proposal changed; review again"
            );
            record.verify_source(&shown.source)?;
            ensure!(
                Source::read(&repo.root)? == shown.source,
                "Source changed; review and resubmit"
            );
            record
                .thread
                .current
                .as_mut()
                .context("Missing proposal")?
                .status = Status::Accepted;
            Ok(())
        })
    }

    pub(super) fn ack(repo: &Repository, id: &str, status: Status) -> Result<()> {
        change(repo, false, |record| {
            let old = record.thread.require(id)?.status;
            let allowed = match old {
                Status::Queued | Status::Uncertain | Status::Unavailable => true,
                Status::Received => status == Status::Received,
                _ => false,
            };
            ensure!(allowed, "Request already advanced");
            record
                .thread
                .current
                .as_mut()
                .context("Missing request")?
                .status = status;
            Ok(())
        })
    }

    pub(super) fn propose(repo: &Repository, id: &str, proposal: Proposal) -> Result<()> {
        proposal.validate()?;
        change(repo, false, |record| {
            let request = record.thread.require(id)?;
            ensure!(
                request.status == Status::Received,
                "Expected a received request"
            );
            record.verify_source(&request.source)?;
            let round = record.thread.current.as_mut().context("Missing request")?;
            round.status = Status::Proposed;
            round.proposal = Some(proposal);
            Ok(())
        })
    }
}
