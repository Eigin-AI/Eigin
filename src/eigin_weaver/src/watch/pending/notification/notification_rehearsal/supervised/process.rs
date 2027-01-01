//! One private connection per child. Acknowledging a record is separate from accepting it.
use super::*;
use crate::watch::storage::{Lease, checked};
use std::{
    io::{Read, Write},
    os::fd::{AsFd, OwnedFd},
    os::unix::{fs::MetadataExt, net::UnixStream},
    process::{Child, Command, Stdio},
};

const LIMIT: Duration = Duration::from_secs(4);

fn channel(stream: UnixStream) -> Result<UnixStream> {
    stream.set_read_timeout(Some(LIMIT))?;
    stream.set_write_timeout(Some(LIMIT))?;
    Ok(stream)
}

fn byte(mut stream: &UnixStream) -> Result<u8> {
    let mut value = [0];
    stream.read_exact(&mut value)?;
    Ok(value[0])
}

// Model a compatible fallback with an independent file lock implementation.
enum Guard {
    Native(Lease),
    Fallback(File, PathBuf),
}

impl Guard {
    fn acquire(f: &Fixture) -> Result<Self> {
        match std::env::var("FIXTURE_ROLE")?.as_str() {
            "Native" => Ok(Self::Native(Lease::acquire(f.history.clone())?)),
            "Fallback" => {
                let path = f.history.join("follow.lock");
                let lock = checked(&path, false)?;
                lock.try_lock()?;
                Ok(Self::Fallback(lock, path))
            }
            _ => anyhow::bail!("unknown role"),
        }
    }
}

impl HeldLock for Guard {
    fn verify(&self) -> Result<&std::path::Path> {
        match self {
            Self::Native(lease) => lease.verify(),
            Self::Fallback(lock, path) => {
                let m = lock.metadata()?;
                ensure!(
                    identity(path, false)? == (m.dev(), m.ino()),
                    "fallback lock changed"
                );
                path.parent().context("missing watcher root")
            }
        }
    }
}

fn challenge(mut stream: &UnixStream, lease: &Guard, stage: u8) -> Result<()> {
    stream.write_all(&[stage])?;
    let token = byte(stream)?;
    lease.verify()?;
    stream.write_all(&[token])?;
    ensure!(byte(stream)? == b'+', "admission closed");
    lease.verify()?;
    Ok(())
}

#[test]
#[ignore = "spawned only by the disposable supervisor"]
fn sender() -> Result<()> {
    let base = std::env::current_dir()?;
    ensure!(
        base.starts_with(std::env::temp_dir().canonicalize()?)
            && base.join("witness/state.json").is_file(),
        "fixture required"
    );
    let input = std::io::stdin().as_fd().try_clone_to_owned()?;
    let mut stream = channel(UnixStream::from(input))?;
    let mut f = Fixture::open(base);
    let mut wall = [0; 8];
    stream.read_exact(&mut wall)?;
    f.clock.as_mut().unwrap().wall = i64::from_be_bytes(wall);
    if std::env::var("FIXTURE_OPS")? == "working" {
        f.rows[0]["agent_status"] = json!("working");
    }
    stream.write_all(&std::process::id().to_be_bytes())?;
    let Ok(lease) = Guard::acquire(&f) else {
        stream.write_all(b"B")?;
        return Ok(());
    };
    let mut tx = Transaction::default();
    loop {
        if challenge(&stream, &lease, b'E').is_err() {
            return Ok(());
        }
        let outcome = tx.checked_cycle(
            Rehearsal {
                repo: &f.repo,
                dir: &f.dir(),
                source: &f,
            },
            (Some(&lease), || challenge(&stream, &lease, b'R')),
            |signal| {
                challenge(&stream, &lease, b'S')?;
                let bytes = serde_json::to_vec(signal)?;
                (&stream).write_all(&u16::try_from(bytes.len())?.to_be_bytes())?;
                (&stream).write_all(&bytes)?;
                ensure!(byte(&stream)? == b'+', "acceptance unknown");
                Ok(())
            },
        );
        if matches!(outcome, Ok(ObservingIdle)) {
            stream.write_all(b"I")?;
            if byte(&stream).ok() != Some(b'+') {
                return Ok(());
            }
            f.advance(5000);
            continue;
        }
        let result = outcome_code(outcome);
        let _ = stream.write_all(&[result]);
        return Ok(());
    }
}

struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) struct Sender {
    process: Reap,
    initial: Witness,
    stream: UnixStream,
    started: Instant,
}

impl Sender {
    pub fn spawn(f: &Fixture, role: Role, wall: i64) -> Result<Self> {
        let initial = Witness::load(&File::open(&f.witness)?)?;
        let base = f.witness.parent().unwrap();
        // An inherited socket pair has no public address or filesystem path limit.
        let (parent, child) = UnixStream::pair()?;
        let mut stream = channel(parent)?;
        let started = Instant::now();
        let test = format!("{}::sender", module_path!().split_once("::").unwrap().1);
        let process = Reap(
            Command::new(std::env::current_exe()?)
                .current_dir(base)
                .stdin(Stdio::from(OwnedFd::from(child)))
                .stdout(Stdio::null())
                .env_clear()
                .env("FIXTURE_ROLE", format!("{role:?}"))
                .env("FIXTURE_OPS", f.rows[0]["agent_status"].as_str().unwrap())
                .env("TMPDIR", std::env::temp_dir().canonicalize()?)
                .args(["--ignored", "--exact", &test, "--nocapture"])
                .spawn()?,
        );
        stream.write_all(&wall.to_be_bytes())?;
        let mut pid = [0; 4];
        stream.read_exact(&mut pid)?;
        ensure!(u32::from_be_bytes(pid) == process.0.id(), "wrong child");
        Ok(Self {
            process,
            initial,
            stream,
            started,
        })
    }

    pub fn verify_initial(&self, f: &Fixture) -> Result<()> {
        self.initial.verify(&File::open(&f.witness)?)
    }

    /// Only one new unconfirmed attempt may extend the original witness.
    pub fn pending(&self, f: &Fixture, at: i64, history: &History) -> Result<Signal> {
        let mut current = serde_json::to_value(Witness::load(&f.dir())?)?;
        let reservation = current["attempts"]
            .as_array_mut()
            .and_then(Vec::pop)
            .context("missing reservation")?;
        let signal: Signal = serde_json::from_value(reservation["signal"].clone())?;
        let mut expected = serde_json::to_value(&self.initial)?;
        if signal == Signal::Idle {
            expected["workers"] = json!(self.initial.expected_idle_workers(history)?);
        }
        ensure!(current == expected, "recording history changed");
        ensure!(
            reservation == json!({"signal":signal,"reserved":at,"submitted":null,"working":null}),
            "reservation changed"
        );
        Ok(signal)
    }

    pub fn expect(&self, stage: u8) -> Result<()> {
        assert_eq!(char::from(byte(&self.stream)?), char::from(stage));
        Ok(())
    }

    pub fn prove(&self, token: u8) -> Result<()> {
        (&self.stream).write_all(&[token])?;
        self.expect(token)?;
        self.fresh()
    }

    pub fn fresh(&self) -> Result<()> {
        ensure!(self.started.elapsed() < LIMIT, "expired cycle");
        Ok(())
    }

    pub fn allow(&self) -> Result<()> {
        (&self.stream).write_all(b"+")?;
        Ok(())
    }

    pub fn signal(&self) -> Result<Signal> {
        let mut size = [0; 2];
        (&self.stream).read_exact(&mut size)?;
        let n = usize::from(u16::from_be_bytes(size));
        ensure!(n <= 256, "oversize signal");
        let mut data = vec![0; n];
        (&self.stream).read_exact(&mut data)?;
        Ok(serde_json::from_slice(&data)?)
    }

    pub fn finish(mut self) -> Result<()> {
        drop(self.stream);
        let start = Instant::now();
        loop {
            if let Some(status) = self.process.0.try_wait()? {
                ensure!(status.success(), "sender failed");
                return Ok(());
            }
            ensure!(start.elapsed() < LIMIT, "sender did not stop");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

pub(super) fn identity(path: &std::path::Path, directory: bool) -> Result<(u64, u64)> {
    let m = checked(path, directory)?.metadata()?;
    Ok((m.dev(), m.ino()))
}

pub(super) fn held(f: &Fixture) -> Result<bool> {
    match checked(&f.history.join("follow.lock"), false)?.try_lock() {
        Ok(()) => Ok(false),
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(e) => Err(e.into()),
    }
}

fn outcome_code(outcome: Result<Outcome>) -> u8 {
    match outcome {
        Ok(OpsWorking) => b'W',
        Ok(Recorded(_)) => b'D',
        Err(e) if e.to_string() == "awaiting uptake" => b'A',
        Err(e) if e.to_string() == "cooldown" => b'C',
        Err(e) if e.to_string() == "reconcile uncertain delivery" => b'U',
        Err(e) if e.to_string() == "pending review" => b'P',
        _ => b'X',
    }
}
