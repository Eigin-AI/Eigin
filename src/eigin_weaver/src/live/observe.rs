//! Bound both process execution and reads from inherited stdout pipes.
use rustix::fs::{OFlags, fcntl_setfl};
use std::{
    io::{ErrorKind, Read},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const LIMIT: usize = 65536;

pub(super) fn metadata(pane: &str, cancel: &AtomicBool) -> Option<Vec<u8>> {
    let mut child = Command::new("herdr")
        .args(["agent", "get", pane])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let result = collect(&mut child, cancel);
    if result.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}

fn collect(child: &mut Child, cancel: &AtomicBool) -> Option<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_millis(650);
    let pipe = child.stdout.take()?;
    fcntl_setfl(&pipe, OFlags::NONBLOCK).ok()?;
    let mut reader = pipe.take((LIMIT + 1) as u64);
    let mut data = Vec::new();
    while !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
        let eof = match reader.read_to_end(&mut data) {
            Ok(_) => true,
            Err(e) if e.kind() == ErrorKind::WouldBlock => false,
            Err(_) => return None,
        };
        if data.len() > LIMIT {
            return None;
        }
        if eof && let Some(status) = child.try_wait().ok()? {
            return status.success().then_some(data);
        }
        thread::sleep(Duration::from_millis(15));
    }
    None
}
