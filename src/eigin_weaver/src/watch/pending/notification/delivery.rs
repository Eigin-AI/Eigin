//! Keep the fallback fence and the private recording witness under both locks.
use super::{Candidate, Evidence, Reading, Rehearsal, Signal, Source, Wake, Work, heartbeat};
use crate::private::RecordingFile;
use crate::watch::{
    observe::history::History,
    storage::{Lease, checked, digest},
};
use crate::{Repository, private};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs::File, os::unix::fs::MetadataExt, path::Path};

const INBOX: &str = "inbox-603/inbox-603.json";
const GOALS: &str = "goals-wake.json";
const HEARTBEAT: &str = "heartbeat-604/delivery.json";
const FILES: &[&str] = &[
    INBOX,
    GOALS,
    "draft-state.json",
    "follow-state.json",
    "follow-assignment.json",
    "pins",
    "inbox-603/approved.json",
    "inbox-603/enrolled.json",
    "heartbeat-604/approved.json",
    "heartbeat-604/enrolled.json",
    "heartbeat-604/assignment.json",
    HEARTBEAT,
];

// Keep descriptors open so unlink/recreate cannot recycle the observed inode.
struct Pin {
    file: File,
    changed: (i64, i64),
}

impl Pin {
    fn new(file: File) -> Result<Self> {
        let meta = file.metadata()?;
        Ok(Self {
            file,
            changed: (meta.ctime(), meta.ctime_nsec()),
        })
    }

    fn published(file: File, mut current: File, expected: &[u8]) -> Result<Self> {
        use std::io::Read;
        let pin = Self::new(file)?;
        let mut bytes = Vec::new();
        (&mut current)
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)?;
        pin.verify(current)?;
        ensure!(bytes == expected, "published contents changed");
        Ok(pin)
    }

    fn verify(&self, current: File) -> Result<()> {
        let old = self.file.metadata()?;
        let new = current.metadata()?;
        ensure!(
            new.nlink() == 1
                && (old.dev(), old.ino()) == (new.dev(), new.ino())
                && self.changed == (new.ctime(), new.ctime_nsec()),
            "recording evidence replaced"
        );
        Ok(())
    }
}

// Native readers validate contents. Pin their identities too, including absence.
fn sources(repo: &Repository) -> Result<Vec<Option<File>>> {
    let mut files = Vec::new();
    let workspace = repo.workspace()?.context("missing workspace")?;
    files.push(private::open_snapshot(&workspace)?);
    files.push(private::open_input(&workspace, "bindings.json")?);
    for dir in [
        repo.reply_dir(false)?,
        repo.ack_dir(false)?,
        repo.discussion_dir(false)?,
        repo.block_dir(false)?,
    ] {
        files.push(
            dir.as_ref()
                .map(private::open_snapshot)
                .transpose()?
                .flatten(),
        );
    }
    Ok(files)
}

/// A sender may already hold the watcher lock across several observation cycles.
pub(super) trait HeldLock {
    fn verify(&self) -> Result<&Path>;
}

enum Ownership<'a> {
    Cycle(Lease),
    Sender(&'a dyn HeldLock),
}

impl Ownership<'_> {
    fn verify(&self) -> Result<&Path> {
        match self {
            Self::Cycle(lease) => lease.verify(),
            Self::Sender(guard) => guard.verify(),
        }
    }
}

pub(super) struct Locks<'a> {
    repo: &'a Repository,
    sources: Vec<Option<Pin>>,
    dir: &'a File,
    // Release the lease before waking the next private-lock waiter.
    lease: Ownership<'a>,
    private: Pin,
    witness: Pin,
    files: Vec<(&'static str, Pin)>,
}

fn snapshot(dir: &File) -> Result<File> {
    private::open_snapshot(dir)?.context("missing recording witness")
}

impl<'a> Locks<'a> {
    pub fn acquire(
        run: &Rehearsal<'a, impl Source>,
        held: Option<&'a dyn HeldLock>,
    ) -> Result<Self> {
        let dir = run.dir;
        let private = Pin::new(private::lock(dir)?)?;
        let witness = Pin::new(snapshot(dir)?)?;
        let root = run
            .repo
            .common
            .parent()
            .context("missing repository")?
            .join(".pi/mr/live-OfAjf2");
        let lease = match held {
            Some(guard) => Ownership::Sender(guard),
            None => Ownership::Cycle(Lease::acquire(root.clone())?),
        };
        ensure!(lease.verify()? == root, "wrong watcher lock scope");
        let files = FILES
            .iter()
            .map(|&name| Ok((name, Pin::new(checked(&root.join(name), false)?)?)))
            .collect::<Result<_>>()?;
        let sources = sources(run.repo)?
            .into_iter()
            .map(|file| file.map(Pin::new).transpose())
            .collect::<Result<_>>()?;
        Ok(Self {
            repo: run.repo,
            sources,
            dir,
            private,
            witness,
            lease,
            files,
        })
    }

    pub fn verify(&self) -> Result<()> {
        self.private.verify(
            private::open_input(self.dir, "state.lock")?.context("missing recording lock")?,
        )?;
        self.witness.verify(snapshot(self.dir)?)?;
        for (pin, file) in self.sources.iter().zip(sources(self.repo)?) {
            match (pin, file) {
                (Some(pin), Some(file)) => pin.verify(file)?,
                (None, None) => (),
                _ => anyhow::bail!("native input changed"),
            }
        }
        let root = self.lease.verify()?;
        for (name, pin) in &self.files {
            pin.verify(checked(&root.join(name), false)?)?;
        }
        #[cfg(test)]
        if let Some(after) = super::notification_rehearsal::AFTER_CHECK.take() {
            after();
        }
        Ok(())
    }

    pub fn save_witness(&mut self, bytes: &[u8]) -> Result<()> {
        let published =
            private::replace_recording(self.dir, RecordingFile::Witness, bytes, || self.verify())?;
        self.witness = Pin::published(published, snapshot(self.dir)?, bytes)?;
        self.verify()
    }

    fn publish(&mut self, inbox: bool, value: &Value) -> Result<()> {
        let (name, target) = if inbox {
            (INBOX, RecordingFile::Inbox)
        } else {
            (GOALS, RecordingFile::Goals)
        };
        self.replace(name, target, value)
    }

    pub fn heartbeat(&mut self, value: &Value) -> Result<()> {
        self.replace(HEARTBEAT, RecordingFile::Heartbeat, value)
    }

    fn replace(&mut self, name: &str, target: RecordingFile, value: &Value) -> Result<()> {
        let root = self.lease.verify()?;
        let path = root.join(name);
        let dir = checked(path.parent().context("missing ledger directory")?, true)?;
        let bytes = serde_json::to_vec(value)?;
        ensure!(bytes.len() <= 131072, "message history full");
        let published = private::replace_recording(&dir, target, &bytes, || self.verify())?;
        let (_, pin) = self
            .files
            .iter_mut()
            .find(|(n, _)| *n == name)
            .context("unbound ledger")?;
        *pin = Pin::published(published, checked(&path, false)?, &bytes)?;
        self.verify()
    }
}

#[cfg(test)]
pub(super) enum Submission {
    Message(bool, Value),
    Heartbeat(Value),
}

pub(super) struct Reservation<'a> {
    baseline: &'a History,
    message: Option<(bool, &'a str)>,
    reserved: Value,
}

impl<'a> Reservation<'a> {
    pub fn reserve(
        locks: &mut Locks,
        evidence: &'a Evidence,
        candidate: &Candidate,
        before: i64,
    ) -> Result<Option<Self>> {
        let baseline = evidence
            .inputs
            .history
            .as_ref()
            .map_err(|e| anyhow::anyhow!(e.reason()))?;
        let reservation = Self::expected(baseline, &evidence.work, candidate, before)?;
        if let Some(r) = &reservation {
            r.publish(locks)?;
        }
        Ok(reservation)
    }

    pub fn expected(
        baseline: &'a History,
        work: &'a Work,
        candidate: &Candidate,
        before: i64,
    ) -> Result<Option<Self>> {
        if let Candidate::Idle(proof) = candidate {
            let reserved = heartbeat::reserve(baseline, proof, before)?;
            return Ok(Some(Self {
                baseline,
                message: None,
                reserved,
            }));
        }
        let signal = candidate.signal();
        let inbox = matches!(signal, Signal::Inbox(_));
        if !inbox && !matches!(signal, Signal::Goals(_)) {
            return Ok(None);
        }
        let mut keys = work.queue.iter().filter_map(|wake| match (signal, wake) {
            (Signal::Inbox(reference), Wake::Inbox { id, revision })
                if reference == &format!("{id}@{revision}") =>
            {
                Some(id.as_str())
            }
            (Signal::Goals(reference), Wake::Goals(token))
                if reference == &digest(token.as_bytes()) =>
            {
                Some(token.as_str())
            }
            _ => None,
        });
        let key = keys.next().context("missing message")?;
        ensure!(keys.next().is_none(), "ambiguous message");
        let mut reserved = baseline.messages(inbox).clone();
        let entries = if inbox { "seen" } else { "requests" };
        ensure!(
            reserved[entries].get(key).is_none(),
            "message already fenced"
        );
        reserved[entries][key] = json!("uncertain");
        Ok(Some(Self {
            baseline,
            message: Some((inbox, key)),
            reserved,
        }))
    }

    pub fn verify(&self, reading: &mut Reading) -> Result<()> {
        let history = reading
            .inputs
            .history
            .as_mut()
            .map_err(|e| anyhow::anyhow!(e.reason()))?;
        match self.message {
            Some((inbox, _)) => history.check_reservation(self.baseline, inbox, &self.reserved),
            None => history.check_heartbeat(self.baseline, &self.reserved),
        }
    }

    fn publish(&self, locks: &mut Locks) -> Result<()> {
        match self.message {
            Some((inbox, _)) => locks.publish(inbox, &self.reserved),
            None => locks.heartbeat(&self.reserved),
        }
    }

    pub fn submitted(mut self, recorded: i64) -> Self {
        self.reserved["sent"] = heartbeat::seconds(recorded);
        if let Some((inbox, key)) = self.message {
            let entries = if inbox { "seen" } else { "requests" };
            self.reserved[entries][key] = json!("submitted");
        } else {
            self.reserved["phase"] = json!("submitted");
            self.reserved["lastWake"]["submittedAt"] = heartbeat::seconds(recorded);
        }
        self
    }

    #[cfg(test)]
    pub fn snapshot(self) -> Submission {
        match self.message {
            Some((inbox, _)) => Submission::Message(inbox, self.reserved),
            None => Submission::Heartbeat(self.reserved),
        }
    }

    pub fn submit(self, locks: &mut Locks, recorded: i64) -> Result<()> {
        self.submitted(recorded).publish(locks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn exchanged_publication_cannot_become_the_new_pin() -> Result<()> {
        for (target, name) in [
            (RecordingFile::Witness, "state.json"),
            (RecordingFile::Heartbeat, "delivery.json"),
            (RecordingFile::Goals, GOALS),
            (RecordingFile::Inbox, "inbox-603.json"),
        ] {
            let root = tempfile::tempdir()?;
            let dir = File::open(root.path())?;
            let path = root.path().join(name);
            let seed = || -> Result<()> {
                fs::write(&path, b"{}")?;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
                Ok(())
            };
            seed()?;
            let published = private::replace_recording(&dir, target, b"{}", || Ok(()))?;
            fs::remove_file(&path)?;
            seed()?;
            assert!(Pin::published(published, File::open(&path)?, b"{}").is_err());
        }
        Ok(())
    }
}
