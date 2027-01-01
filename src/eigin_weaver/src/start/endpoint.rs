//! The socket locates the owner. Only the common directory lock elects it.
use crate::local::Repository;
use anyhow::{Result, bail, ensure};
use std::{
    fs::{self, DirBuilder, File, Metadata, TryLockError},
    io::{self, ErrorKind},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Identity = (u64, u64);

fn identity(meta: &Metadata) -> Identity {
    (meta.dev(), meta.ino())
}

fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn checked(path: &Path, directory: bool) -> Result<Identity> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.uid() == rustix::process::geteuid().as_raw(),
        "Foreign Weaver endpoint"
    );
    if directory {
        ensure!(
            meta.is_dir() && meta.mode() & 0o7777 == 0o700,
            "Unsafe Weaver directory"
        );
    } else {
        ensure!(
            meta.file_type().is_socket() && meta.nlink() == 1,
            "Unsafe Weaver socket"
        );
    }
    Ok(identity(&meta))
}

pub(super) enum Connection {
    Owner(Endpoint),
    Attached(UnixStream),
}

pub(super) struct Endpoint {
    pub listener: UnixListener,
    path: PathBuf,
    directory: Identity,
    socket: Identity,
    _lease: File,
}

impl Endpoint {
    pub fn open(repo: &Repository) -> Result<Connection> {
        let uid = rustix::process::geteuid().as_raw();
        let dir = PathBuf::from(format!("/tmp/weaver-{uid}-{}", repo.scope()));
        let lease = File::open(&repo.common)?;
        match lease.try_lock() {
            Ok(()) => (),
            Err(TryLockError::WouldBlock) => return attach(&dir).map(Connection::Attached),
            Err(err) => return Err(err.into()),
        }
        match DirBuilder::new().mode(0o700).create(&dir) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e.into()),
            _ => (),
        }
        let directory = checked(&dir, true)?;
        let path = dir.join("s");
        clear_stale(&dir, &path, directory)?;
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        let socket = checked(&path, false)?;
        let endpoint = Self {
            listener,
            path,
            directory,
            socket,
            _lease: lease,
        };
        endpoint.verify()?;
        Ok(Connection::Owner(endpoint))
    }

    pub fn verify(&self) -> Result<()> {
        ensure!(
            checked(self.path.parent().unwrap(), true)? == self.directory
                && checked(&self.path, false)? == self.socket,
            "Weaver endpoint changed"
        );
        Ok(())
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if self.verify().is_ok() && fs::remove_file(&self.path).is_ok() {
            let _ = fs::remove_dir(self.path.parent().unwrap());
        }
    }
}

// A saturated Unix accept queue can block connect before a stream timeout applies.
// Timeout is fatal to the CLI; the process exits without waiting for the probe.
fn connect(path: &Path, deadline: Instant) -> io::Result<UnixStream> {
    let path = path.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new().spawn(move || {
        let _ = tx.send(UnixStream::connect(path));
    })?;
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| io::Error::new(ErrorKind::TimedOut, "Weaver socket unavailable"))?
}

fn clear_stale(dir: &Path, path: &Path, directory: Identity) -> Result<()> {
    if present(path)? {
        let stale = checked(path, false)?;
        match connect(path, Instant::now() + Duration::from_secs(3)) {
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => (),
            _ => bail!("Weaver socket still active or ambiguous"),
        }
        ensure!(
            checked(dir, true)? == directory && checked(path, false)? == stale,
            "Weaver endpoint changed"
        );
        fs::remove_file(path)?;
    }
    Ok(())
}

fn attach(dir: &Path) -> Result<UnixStream> {
    let path = dir.join("s");
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Some(stream) = try_connect(dir, &path, deadline)? {
            return Ok(stream);
        }
        thread::sleep(Duration::from_millis(25));
    }
    bail!("Weaver lock held; owner unavailable")
}

fn try_connect(dir: &Path, path: &Path, deadline: Instant) -> Result<Option<UnixStream>> {
    if !present(dir)? {
        return Ok(None);
    }
    let directory = checked(dir, true)?;
    if !present(path)? {
        return Ok(None);
    }
    let socket = checked(path, false)?;
    match connect(path, deadline) {
        Ok(stream) => {
            ensure!(
                checked(dir, true)? == directory && checked(path, false)? == socket,
                "Weaver endpoint changed"
            );
            Ok(Some(stream))
        }
        Err(e) if matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound) => {
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}
