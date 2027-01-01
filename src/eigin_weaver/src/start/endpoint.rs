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
    Owner(Box<Endpoint>),
    Attached(UnixStream),
}

pub(super) struct Endpoint {
    pub summary: Option<Port>,
    pub legacy: Port,
    pub current: Port,
    pub detailed: Port,
    _lease: File,
}

/// Separate listener names keep W1 clients on lifecycle events only.
pub(crate) struct Port {
    pub listener: UnixListener,
    path: PathBuf,
    directory: Identity,
    socket: Identity,
}

impl Endpoint {
    pub fn open(repo: &Repository, observe: bool) -> Result<Connection> {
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
        let current = Port::bind(&dir, directory, "s2")?;
        let detailed = Port::bind(&dir, directory, "s3")?;
        let summary = observe
            .then(|| Port::bind(&dir, directory, "s4"))
            .transpose()?;
        let legacy = Port::bind(&dir, directory, "s")?;
        let endpoint = Self {
            summary,
            legacy,
            current,
            detailed,
            _lease: lease,
        };
        endpoint.verify()?;
        Ok(Connection::Owner(Box::new(endpoint)))
    }

    pub fn verify(&self) -> Result<()> {
        if let Some(port) = &self.summary {
            port.verify()?;
        }
        self.detailed.verify()?;
        self.current.verify()?;
        self.legacy.verify()
    }
}

impl Port {
    fn bind(dir: &Path, directory: Identity, name: &str) -> Result<Self> {
        let path = dir.join(name);
        clear_stale(dir, &path, directory)?;
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        let socket = checked(&path, false)?;
        Ok(Self {
            listener,
            path,
            directory,
            socket,
        })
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

impl Drop for Port {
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
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        if let Some(stream) = try_connect(dir, deadline)? {
            return Ok(stream);
        }
        thread::sleep(Duration::from_millis(25));
    }
    bail!("Weaver lock held; owner unavailable")
}

#[derive(PartialEq)]
struct Addresses {
    directory: Identity,
    legacy: Identity,
    current: Option<Identity>,
    detailed: Option<Identity>,
    summary: Option<Identity>,
}

impl Addresses {
    // Every owner publishes s last. Only W1 owners omit s2.
    fn read(dir: &Path) -> Result<Option<Self>> {
        if !present(dir)? {
            return Ok(None);
        }
        let directory = checked(dir, true)?;
        let current = dir.join("s2");
        let current = present(&current)?
            .then(|| checked(&current, false))
            .transpose()?;
        let detail = dir.join("s3");
        let detailed = present(&detail)?
            .then(|| checked(&detail, false))
            .transpose()?;
        let summary = dir.join("s4");
        let summary = present(&summary)?
            .then(|| checked(&summary, false))
            .transpose()?;
        let legacy = dir.join("s");
        if !present(&legacy)? {
            return Ok(None);
        }
        Ok(Some(Self {
            directory,
            summary,
            legacy: checked(&legacy, false)?,
            current,
            detailed,
        }))
    }
}

fn try_connect(dir: &Path, deadline: Instant) -> Result<Option<UnixStream>> {
    let Some(addresses) = Addresses::read(dir)? else {
        return Ok(None);
    };
    let result = connect_view(dir, &addresses, deadline);
    match result {
        Ok(stream) => {
            ensure!(
                Addresses::read(dir)? == Some(addresses),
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

impl Endpoint {
    pub(super) fn control_port(&self) -> Result<Port> {
        Port::bind(
            self.current.path.parent().unwrap(),
            self.current.directory,
            "c",
        )
    }
}

pub(super) fn control(repo: &Repository) -> Result<UnixStream> {
    let uid = rustix::process::geteuid().as_raw();
    let dir = PathBuf::from(format!("/tmp/weaver-{uid}-{}", repo.scope()));
    let path = dir.join("c");
    let identity = || -> Result<_> {
        Ok((
            checked(&dir, true)?,
            checked(&dir.join("s3"), false)?,
            checked(&path, false)?,
        ))
    };
    let before = identity()?;
    let stream = connect(&path, Instant::now() + Duration::from_secs(1))?;
    ensure!(before == identity()?, "Owner changed");
    Ok(stream)
}

// A crashed detailed owner can leave s3 behind when a W2 owner takes the lease.
fn connect_view(dir: &Path, addresses: &Addresses, deadline: Instant) -> io::Result<UnixStream> {
    if addresses.current.is_none() {
        return connect(&dir.join("s"), deadline);
    }
    if addresses.detailed.is_none() {
        return connect(&dir.join("s2"), deadline);
    }
    let versions = if addresses.summary.is_some() {
        &["s4", "s3"][..]
    } else {
        &["s3"][..]
    };
    for name in versions {
        match connect(&dir.join(name), deadline) {
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound) => {
                continue;
            }
            result => return result,
        }
    }
    connect(&dir.join("s2"), deadline)
}
