//! W1 lifecycle, W2 coarse status, W3 coverage and W4 bounded owner summaries.
use super::{Endpoint, Status, Summary};
type Reading = (i64, Status, Option<Summary>);
const MAX: usize = 1024;

#[derive(serde::Serialize, serde::Deserialize)]
struct Frame {
    version: u8,
    sample: i64,
    status: u8,
    summary: Option<Summary>,
}

fn encode(sample: i64, status: Status, summary: Option<Summary>) -> Result<Vec<u8>> {
    let data = serde_json::to_vec(&Frame {
        version: 1,
        sample,
        status: status as u8,
        summary,
    })?;
    ensure!(data.len() <= MAX, "Summary too large");
    let mut bytes = vec![0];
    bytes.extend((data.len() as u16).to_be_bytes());
    bytes.extend(data);
    Ok(bytes)
}

fn decode(data: &[u8]) -> Result<Option<(usize, Reading)>> {
    if data.len() < 3 {
        return Ok(None);
    }
    let n = u16::from_be_bytes([data[1], data[2]]) as usize;
    ensure!((1..=MAX).contains(&n), "Invalid summary size");
    let Some(body) = data.get(3..3 + n) else {
        return Ok(None);
    };
    let frame: Frame =
        serde_json::from_slice(body).map_err(|_| anyhow::anyhow!("Invalid summary"))?;
    ensure!(
        frame.version == 1 && frame.summary.as_ref().is_none_or(Summary::valid),
        "Invalid owner summary"
    );
    let status = Status::decode(frame.status)
        .filter(|s| *s != Status::Off)
        .ok_or_else(|| anyhow::anyhow!("Invalid status"))?;
    Ok(Some((n + 3, (frame.sample, status, frame.summary))))
}

fn decision(summary: &Summary) -> Result<()> {
    writeln!(io::stdout(), "Coordination · {}", summary.line())?;
    Ok(())
}

use anyhow::{Result, bail, ensure};
use std::{
    io::{self, ErrorKind, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    time::{Duration, Instant},
};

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

fn report(status: Status) -> Result<()> {
    writeln!(
        io::stdout(),
        "Native observation · {} · no sends",
        status.label()
    )?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Protocol {
    Lifecycle,
    Coarse,
    Detailed,
    Summary,
}

impl Protocol {
    fn hello(self) -> &'static [u8; 2] {
        match self {
            Self::Lifecycle => b"W1",
            Self::Coarse => b"W2",
            Self::Detailed => b"W3",
            Self::Summary => b"W4",
        }
    }
}

struct Peer {
    stream: UnixStream,
    protocol: Protocol,
}

impl Peer {
    fn send(&mut self, event: u8) -> bool {
        matches!(self.stream.write(&[event]), Ok(1))
    }

    fn refresh(&mut self, reading: &Reading) -> bool {
        let (sample, status, summary) = reading;
        let status = *status;
        if self.protocol == Protocol::Summary {
            return encode(*sample, status, summary.clone())
                .is_ok_and(|bytes| self.stream.write_all(&bytes).is_ok());
        }
        if self.protocol == Protocol::Lifecycle {
            return true;
        }
        let status = if self.protocol == Protocol::Detailed {
            status
        } else {
            status.legacy()
        };
        let mut frame = [status as u8; 9];
        frame[1..].copy_from_slice(&sample.to_be_bytes());
        self.stream.write_all(&frame).is_ok()
    }

    fn connected(&mut self) -> bool {
        matches!(self.stream.read(&mut [0]),Err(e) if e.kind()==ErrorKind::WouldBlock)
    }
}

#[derive(Default)]
pub(super) struct Peers {
    views: Vec<Peer>,
    latest: Option<Reading>,
}

impl Peers {
    pub fn update(&mut self, endpoint: &Endpoint, reading: Reading, logs: bool) -> Result<()> {
        let count = self.views.len();
        self.views.retain_mut(Peer::connected);
        if self.latest.as_ref() != Some(&reading) {
            self.views.retain_mut(|peer| peer.refresh(&reading));
            if logs {
                self.report_changes(&reading)?;
            }
            self.latest = Some(reading);
        }
        for _ in self.views.len()..count {
            self.broadcast(b'-', logs)?;
        }
        if let Some(port) = &endpoint.summary {
            self.accept(&port.listener, Protocol::Summary, logs)?;
        }
        self.accept(&endpoint.detailed.listener, Protocol::Detailed, logs)?;
        self.accept(&endpoint.current.listener, Protocol::Coarse, logs)?;
        self.accept(&endpoint.legacy.listener, Protocol::Lifecycle, logs)
    }

    fn report_changes(&self, reading: &Reading) -> Result<()> {
        let latest = self.latest.as_ref();
        if latest.map(|r| r.1) != Some(reading.1) {
            report(reading.1)?;
        }
        if let Some(summary) = reading
            .2
            .as_ref()
            .filter(|s| Some(*s) != latest.and_then(|r| r.2.as_ref()))
        {
            decision(summary)?;
        }
        Ok(())
    }

    fn accept(&mut self, listener: &UnixListener, protocol: Protocol, logs: bool) -> Result<()> {
        for incoming in listener.incoming().take(16) {
            let mut stream = match incoming {
                Ok(peer) => peer,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            };
            stream.set_nonblocking(true)?;
            if self.views.len() >= 64 || stream.write_all(protocol.hello()).is_err() {
                continue;
            }
            let mut peer = Peer { stream, protocol };
            if self.latest.as_ref().is_some_and(|r| !peer.refresh(r)) {
                continue;
            }
            self.views.push(peer);
            self.broadcast(b'+', logs)?;
        }
        Ok(())
    }

    fn broadcast(&mut self, event: u8, logs: bool) -> Result<()> {
        let mut pending = 1;
        let mut next = event;
        while pending > 0 {
            let before = self.views.len();
            self.views.retain_mut(|peer| peer.send(next));
            if logs {
                log(next)?;
            }
            if next == b'!' {
                break;
            }
            pending = pending - 1 + (before - self.views.len());
            next = b'-';
        }
        Ok(())
    }

    pub fn stop(&mut self, logs: bool) {
        let _ = self.broadcast(b'!', logs);
    }
}

pub(super) struct Feed {
    stream: UnixStream,
    pending: Vec<u8>,
    last: Option<(Instant, i64)>,
    reported: Option<Status>,
    extended: bool,
    summary: Option<Summary>,
    logged: Option<Summary>,
}

impl Feed {
    pub fn open(mut stream: UnixStream) -> Result<Self> {
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut hello = [0; 2];
        stream.read_exact(&mut hello)?;
        ensure!(
            matches!(&hello, b"W1" | b"W2" | b"W3" | b"W4"),
            "Unknown Weaver owner"
        );
        let mut pending = Vec::new();
        let extended = &hello == b"W4";
        if extended {
            pending.resize(3, 0);
            stream.read_exact(&mut pending)?;
            let n = u16::from_be_bytes([pending[1], pending[2]]) as usize;
            ensure!(
                pending[0] == 0 && (1..=MAX).contains(&n),
                "Missing owner summary"
            );
            pending.resize(n + 3, 0);
            stream.read_exact(&mut pending[3..])?;
        } else if &hello != b"W1" {
            pending.resize(9, 0);
            stream.read_exact(&mut pending)?;
            ensure!(
                Status::decode(pending[0]).is_some(),
                "Missing initial observation"
            );
        }
        stream.set_nonblocking(true)?;
        Ok(Self {
            stream,
            pending,
            last: None,
            reported: None,
            extended,
            summary: None,
            logged: None,
        })
    }

    pub fn poll(
        &mut self,
        status: &mut Status,
        summary: &mut Option<Summary>,
        logs: bool,
    ) -> Result<bool> {
        if !self.drain(status, logs)? {
            return Ok(false);
        }
        self.display(status, logs)?;
        *summary = self.summary.clone();
        Ok(true)
    }

    fn drain(&mut self, status: &mut Status, logs: bool) -> Result<bool> {
        let mut buffer = [0; 256];
        while self.consume(status, logs)? {
            match self.stream.read(&mut buffer) {
                Ok(0) => return disconnected(logs),
                Ok(n) => self.pending.extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(true),
                Err(e) if e.kind() == ErrorKind::ConnectionReset => return Ok(false),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(false)
    }

    // W2 status bytes carry the original sample time, even across a paused view.
    fn consume(&mut self, status: &mut Status, logs: bool) -> Result<bool> {
        let mut used = 0;
        while let Some(&event) = self.pending.get(used) {
            if self.extended && event == 0 {
                let Some((size, (at, update, summary))) = decode(&self.pending[used..])? else {
                    break;
                };
                self.last = Some((Instant::now(), at));
                *status = update;
                self.summary = summary;
                self.display(status, logs)?;
                used += size;
            } else if let Some(update) = Status::decode(event) {
                ensure!(!self.extended, "Expected summary");
                let Some(frame) = self.pending[used..].first_chunk::<9>() else {
                    break;
                };
                let at = i64::from_be_bytes(frame[1..].try_into()?);
                self.last = (update != Status::Off).then(|| (Instant::now(), at));
                *status = update;
                self.display(status, logs)?;
                used += 9;
            } else {
                ensure!(matches!(event, b'+' | b'-' | b'!'), "Invalid session event");
                if logs {
                    log(event)?;
                }
                if event == b'!' {
                    return Ok(false);
                }
                used += 1;
            }
        }
        self.pending.drain(..used);
        Ok(true)
    }

    fn display(&mut self, status: &mut Status, logs: bool) -> Result<()> {
        if self.expired() || *status == Status::Stale {
            *status = Status::Stale;
            self.summary = None;
        }
        if logs && self.logged != self.summary {
            if let Some(s) = &self.summary {
                decision(s)?;
            }
            self.logged = self.summary.clone();
        }
        if logs && self.reported != Some(*status) {
            report(*status)?;
            self.reported = Some(*status);
        }
        Ok(())
    }

    fn expired(&self) -> bool {
        let Some((received, sample)) = self.last else {
            return false;
        };
        let age = chrono::Utc::now().timestamp_millis().saturating_sub(sample);
        !(0..=6000).contains(&age) || received.elapsed() > Duration::from_secs(6)
    }
}

fn disconnected(logs: bool) -> Result<bool> {
    if logs {
        writeln!(io::stdout(), "Weaver owner disconnected")?;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_summary_ignores_extensions_and_expires_with_sample() {
        let (mut owner, view) = UnixStream::pair().unwrap();
        let data=serde_json::json!({"sample":1,"status":Status::Review as u8,"version":1,"extra":42,"summary":{
            "lane":"Follow","reference":format!("{}@1","a".repeat(64)),"action":"review saved notice","defer":"hold","remaining":1
        }}).to_string();
        owner.write_all(b"W4\x00").unwrap();
        owner.write_all(&(data.len() as u16).to_be_bytes()).unwrap();
        owner.write_all(data.as_bytes()).unwrap();
        let mut feed = Feed::open(view).unwrap();
        let mut status = Status::Checking;
        let mut summary = None;
        assert!(feed.poll(&mut status, &mut summary, false).unwrap());
        assert_eq!(status, Status::Stale);
        assert!(summary.is_none());
        owner.write_all(&[0, 4, 1]).unwrap();
        assert!(feed.poll(&mut status, &mut summary, false).is_err());
    }

    #[test]
    fn backpressure_reports_departure_without_stalling_other_views() {
        let (full, _idle) = UnixStream::pair().unwrap();
        full.set_nonblocking(true).unwrap();
        let mut full = Peer {
            stream: full,
            protocol: Protocol::Lifecycle,
        };
        while full.send(b'+') {}
        let (healthy, mut observer) = UnixStream::pair().unwrap();
        observer
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut peers = Peers {
            views: vec![
                full,
                Peer {
                    stream: healthy,
                    protocol: Protocol::Coarse,
                },
            ],
            latest: None,
        };
        peers.broadcast(b'+', false).unwrap();
        peers.broadcast(b'!', false).unwrap();
        let mut received = [0; 3];
        observer.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"+-!");
    }
}
