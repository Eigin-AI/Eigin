use anyhow::{Context, Result, bail};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::registry::{Record, Registry};

static CANCELLED: AtomicI32 = AtomicI32::new(0);

extern "C" fn cancel(signal: libc::c_int) {
    CANCELLED.store(signal, Ordering::Relaxed);
}

pub struct Signals(Vec<(libc::c_int, libc::sighandler_t)>);

impl Signals {
    pub fn install() -> Result<Self> {
        CANCELLED.store(0, Ordering::Relaxed);
        let mut handlers = Self(Vec::new());
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // The handler only stores a lock-free atomic; installation precedes child spawning.
            let previous =
                unsafe { libc::signal(signal, cancel as *const () as libc::sighandler_t) };
            if previous == libc::SIG_ERR {
                bail!("Could not install iOS cancellation handler");
            }
            handlers.0.push((signal, previous));
        }
        Ok(handlers)
    }

    pub fn cancelled(&self) -> Option<i32> {
        match CANCELLED.load(Ordering::Relaxed) {
            0 => None,
            signal => Some(signal),
        }
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for (signal, handler) in &self.0 {
            unsafe {
                libc::signal(*signal, *handler);
            }
        }
    }
}

pub fn active(group: i32) -> bool {
    if group <= 0 {
        return false;
    }
    unsafe {
        libc::kill(-group, 0) == 0
            || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
}

pub fn inherit(command: &mut Command, lease: &File) {
    let fd = lease.as_raw_fd();
    // Keep the lease alive in descendants if their manager dies during creation or execution.
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

struct Group(Child);

impl Group {
    fn id(&self) -> i32 {
        self.0.id() as i32
    }

    fn signal(&self, signal: i32) {
        unsafe {
            libc::kill(-self.id(), signal);
        }
    }

    fn drain(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let _ = self.0.try_wait();
            if !active(self.id()) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        if active(self.id()) {
            self.signal(libc::SIGKILL);
            let _ = self.0.wait();
            self.drain(Duration::from_secs(5));
        }
    }
}

pub fn run(
    command: &mut Command,
    lease: &File,
    registry: &Registry,
    key: &str,
    record: &mut Record,
    signals: &Signals,
) -> Result<i32> {
    if let Some(signal) = signals.cancelled() {
        return Ok(128 + signal);
    }
    command.process_group(0);
    inherit(command, lease);
    let mut group = Group(command.spawn().context("starting iOS command")?);
    record.process_group = Some(group.id());
    registry.save(key, record)?;
    let mut cancellation = None;
    let status = loop {
        if signals.cancelled().is_some() {
            let deadline = cancellation.get_or_insert_with(|| {
                group.signal(libc::SIGTERM);
                Instant::now() + Duration::from_secs(15)
            });
            if Instant::now() >= *deadline {
                group.signal(libc::SIGKILL);
            }
        }
        if let Some(status) = group.0.try_wait()? {
            break status;
        }
        sleep(Duration::from_millis(50));
    };
    if !group.drain(Duration::from_secs(15)) {
        group.signal(libc::SIGKILL);
        if !group.drain(Duration::from_secs(5)) {
            bail!("iOS child processes still active; retaining their resources");
        }
    }
    record.process_group = None;
    registry.save(key, record)?;
    Ok(signals
        .cancelled()
        .map(|signal| 128 + signal)
        .unwrap_or_else(|| status.code().unwrap_or(128 + status.signal().unwrap_or(1))))
}
