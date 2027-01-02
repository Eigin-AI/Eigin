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
        frame.version == 1
            && frame
                .summary
                .as_ref()
                .is_none_or(|s| s.valid() && s.valid_delivery(frame.sample)),
        "Invalid owner summary"
    );
    let status = Status::decode(frame.status)
        .filter(|s| *s != Status::Off)
        .ok_or_else(|| anyhow::anyhow!("Invalid status"))?;
    Ok(Some((n + 3, (frame.sample, status, frame.summary))))
}

fn decision(summary: &Summary) -> Result<()> {
    writeln!(io::stdout(), "Coordination · {}", summary.line())?;
    if let Some(report) = summary.delivery {
        writeln!(io::stdout(), "Delivery · {}", report.label(usize::MAX))?;
    }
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
            .filter(|s| !s.same_decision(latest.and_then(|r| r.2.as_ref())))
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

struct Receipt {
    sample: i64,
    wall: i64,
    instant: Instant,
}

impl Receipt {
    fn new(sample: i64) -> Self {
        Self {
            sample,
            wall: chrono::Utc::now().timestamp_millis(),
            instant: Instant::now(),
        }
    }

    fn current(&self, wall: i64, elapsed: i64) -> Option<i64> {
        let age = self.wall.saturating_sub(self.sample);
        let monotonic = self.wall.saturating_add(elapsed);
        let now = wall.max(monotonic);
        ((0..=6000).contains(&age)
            && wall >= self.wall
            && wall.abs_diff(monotonic) < 1000
            && now.saturating_sub(self.sample) <= 6000)
            .then_some(now)
    }
}

pub(super) struct Feed {
    stream: UnixStream,
    pending: Vec<u8>,
    last: Option<Receipt>,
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
                self.last = Some(Receipt::new(at));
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
                self.last = (update != Status::Off).then(|| Receipt::new(at));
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

    fn expire(&mut self, status: &mut Status) {
        let Some(last) = &self.last else { return };
        let now = last.current(
            chrono::Utc::now().timestamp_millis(),
            last.instant.elapsed().as_millis() as i64,
        );
        if let Some(at) = now.filter(|_| *status != Status::Stale) {
            if let Some(summary) = &mut self.summary {
                summary.expire(at);
            }
        } else {
            *status = Status::Stale;
            self.summary = None;
        }
    }

    fn display(&mut self, status: &mut Status, logs: bool) -> Result<()> {
        self.expire(status);
        if !logs {
            return Ok(());
        }
        self.log_decision()?;
        if self.reported != Some(*status) {
            report(*status)?;
            self.reported = Some(*status);
        }
        Ok(())
    }

    fn log_decision(&mut self) -> Result<()> {
        let Some(summary) = &self.summary else {
            self.logged = None;
            return Ok(());
        };
        if !summary.same_decision(self.logged.as_ref()) {
            decision(summary)?;
            self.logged = Some(summary.clone());
        }
        Ok(())
    }
}

fn disconnected(logs: bool) -> Result<bool> {
    if logs {
        writeln!(io::stdout(), "Weaver owner disconnected")?;
    }
    Ok(false)
}

/// Deliver a fixture inventory through the linked-view frame codec.
#[cfg(test)]
pub(crate) fn fixture_view(summary: &Summary, status: Status) -> Result<Summary> {
    let data = encode(1, status, Some(summary.clone()))?;
    let Some((_, (_, received, Some(view)))) = decode(&data)? else {
        bail!("Incomplete frame")
    };
    ensure!(received == status, "Changed owner status");
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_sample_spends_its_remaining_budget_only_once() {
        let r = Receipt {
            sample: 1000,
            wall: 6000,
            instant: Instant::now(),
        };
        assert_eq!(r.current(7000, 1000), Some(7000));
        assert_eq!(r.current(6500, 1001), None);
        assert_eq!(r.current(6000, 2000), None);
        assert_eq!(r.current(5999, 0), None);
        assert_eq!(r.current(7000, 0), None);
    }

    #[test]
    fn delayed_attachment_cannot_renew_external_coverage() -> Result<()> {
        use crate::watch::pending::Report;
        let (mut owner, view) = UnixStream::pair()?;
        let now = chrono::Utc::now().timestamp_millis();
        let sample = now - 2000;
        let mut summary = Summary {
            lane: None,
            reference: String::new(),
            action: "local inventory checked".into(),
            defer: String::new(),
            remaining: 0,
            delivery: Some(Report::Reported(now - 1)),
        };
        owner.write_all(b"W4")?;
        owner.write_all(&encode(sample, Status::Idle, Some(summary.clone()))?)?;
        let mut feed = Feed::open(view)?;
        let mut status = Status::Checking;
        let mut received = None;
        assert!(feed.poll(&mut status, &mut received, false)?);
        assert_eq!(status, Status::Idle);
        assert_eq!(received.unwrap().delivery, Some(Report::Stale));
        println!("Delayed attachment: stale coverage; refresh while the owner sample is current");
        summary.delivery = Some(Report::Reported(sample + 8000));
        assert!(decode(&encode(sample, status, Some(summary.clone()))?).is_ok());
        let mut refreshed = summary.clone();
        refreshed.delivery = Some(Report::Reported(sample + 7999));
        assert!(refreshed.same_decision(Some(&summary)));
        refreshed.expire(sample + 8000);
        assert!(!refreshed.same_decision(Some(&summary)));
        for reason in [
            "reconcile uncertain delivery",
            "follow revision unverified",
            "delivery history unverified",
            "repository scope unverified",
            "cooldown; worker assignment unverified",
        ] {
            summary.defer = reason.into();
            assert!(summary.valid());
            assert!(decode(&encode(sample, status, Some(summary.clone()))?).is_err());
        }
        summary.defer.clear();
        for expiry in [sample - 1, sample + 8001] {
            summary.delivery = Some(Report::Reported(expiry));
            assert!(decode(&encode(sample, status, Some(summary.clone()))?).is_err());
        }
        Ok(())
    }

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
