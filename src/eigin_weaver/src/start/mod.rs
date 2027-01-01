//! Foreground session shared by linked worktrees.
mod endpoint;

use crate::{live, local::Repository};
use anyhow::{Result, bail, ensure};
use endpoint::{Connection, Endpoint};
use std::{
    io::{self, ErrorKind, IsTerminal, Read, Write},
    os::unix::net::UnixStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// Run or join a foreground Weaver session.
#[derive(clap::Args)]
pub(crate) struct Start {
    /// Print session events instead of opening the dashboard.
    #[arg(long)]
    headless: bool,
}

impl Start {
    /// The invoking process owns either the session or just its view.
    pub(crate) fn run(self, repo: &Repository) -> Result<()> {
        ensure!(
            self.headless || (io::stdin().is_terminal() && io::stdout().is_terminal()),
            "weaver start requires a terminal or --headless"
        );
        let stop = Arc::new(AtomicBool::new(false));
        for &signal in signal_hook::consts::TERM_SIGNALS {
            signal_hook::flag::register(signal, stop.clone())?;
        }
        let mut session = Session::open(repo, self.headless)?;
        if !self.headless {
            return live::dashboard(repo, &mut session, stop);
        }
        while !stop.load(Ordering::Relaxed) && session.poll()? {
            thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}

enum Role {
    Owner {
        peers: Vec<UnixStream>,
        endpoint: Endpoint,
    },
    View(UnixStream),
}

/// A single-byte event keeps writes atomic with respect to the polling loop.
fn send(peer: &mut UnixStream, event: u8) -> bool {
    matches!(peer.write(&[event]), Ok(1))
}

fn broadcast(peers: &mut Vec<UnixStream>, event: u8, logs: bool) -> Result<()> {
    let mut pending = 1;
    let mut next = event;
    while pending > 0 {
        let before = peers.len();
        peers.retain_mut(|peer| send(peer, next));
        if logs {
            log(next)?;
        }
        if next == b'!' {
            break;
        }
        pending = pending - 1 + (before - peers.len());
        next = b'-';
    }
    Ok(())
}

fn log(event: u8) -> Result<()> {
    let line = match event {
        b'+' => "View attached",
        b'-' => "View detached",
        b'!' => "Weaver owner stopped",
        _ => bail!("Unexpected Weaver event"),
    };
    writeln!(io::stdout(), "{line}")?;
    Ok(())
}

/// Poll the same owner stream from the dashboard or the log view.
pub(crate) struct Session {
    role: Role,
    logs: bool,
}

impl Session {
    fn open(repo: &Repository, logs: bool) -> Result<Self> {
        let role = match Endpoint::open(repo)? {
            Connection::Owner(endpoint) => {
                if logs {
                    writeln!(io::stdout(), "Weaver started · owner · Ctrl-C stops Weaver")?;
                }
                Role::Owner {
                    peers: Vec::new(),
                    endpoint,
                }
            }
            Connection::Attached(mut stream) => {
                stream.set_read_timeout(Some(Duration::from_secs(3)))?;
                let mut hello = [0; 2];
                stream.read_exact(&mut hello)?;
                ensure!(&hello == b"W1", "Unknown Weaver owner");
                stream.set_nonblocking(true)?;
                if logs {
                    writeln!(
                        io::stdout(),
                        "Weaver is already running · Ctrl-C detaches this view"
                    )?;
                }
                Role::View(stream)
            }
        };
        Ok(Self { role, logs })
    }

    /// Describe the effect of exiting this terminal.
    pub(crate) fn label(&self) -> &'static str {
        match self.role {
            Role::Owner { .. } => "Owner · Ctrl-C stops Weaver",
            Role::View(_) => "Attached · Ctrl-C detaches · Weaver is already running",
        }
    }

    /// Return false when the owner ends the session.
    pub(crate) fn poll(&mut self) -> Result<bool> {
        match &mut self.role {
            Role::Owner { peers, endpoint } => {
                endpoint.verify()?;
                let count = peers.len();
                peers.retain_mut(
                    |peer| matches!(peer.read(&mut [0]),Err(e) if e.kind()==ErrorKind::WouldBlock),
                );
                for _ in peers.len()..count {
                    broadcast(peers, b'-', self.logs)?;
                }
                for incoming in endpoint.listener.incoming().take(16) {
                    let mut peer = match incoming {
                        Ok(peer) => peer,
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => return Err(e.into()),
                    };
                    peer.set_nonblocking(true)?;
                    if peers.len() < 64 && peer.write_all(b"W1").is_ok() {
                        peers.push(peer);
                        broadcast(peers, b'+', self.logs)?;
                    }
                }
                Ok(true)
            }
            Role::View(stream) => follow(stream, self.logs),
        }
    }
}

fn follow(stream: &mut UnixStream, logs: bool) -> Result<bool> {
    let mut buffer = [0; 256];
    // A final batch of lifecycle events can precede EOF after an owner crash.
    loop {
        let count = match stream.read(&mut buffer) {
            Ok(0) => {
                if logs {
                    writeln!(io::stdout(), "Weaver owner disconnected")?;
                }
                return Ok(false);
            }
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(true),
            Err(e) if e.kind() == ErrorKind::ConnectionReset => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        for &event in &buffer[..count] {
            if logs {
                log(event)?;
            }
            if event == b'!' {
                return Ok(false);
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Role::Owner { peers, .. } = &mut self.role {
            let _ = broadcast(peers, b'!', self.logs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backpressure_reports_departure_without_stalling_other_views() {
        let (mut full, _idle) = UnixStream::pair().unwrap();
        full.set_nonblocking(true).unwrap();
        while send(&mut full, b'+') {}
        let (healthy, mut observer) = UnixStream::pair().unwrap();
        observer
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut peers = vec![full, healthy];
        broadcast(&mut peers, b'+', false).unwrap();
        broadcast(&mut peers, b'!', false).unwrap();
        let mut received = [0; 3];
        observer.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"+-!");
    }
}
