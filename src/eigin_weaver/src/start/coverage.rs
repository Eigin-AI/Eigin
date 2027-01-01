//! One bounded request at a time, served by the elected sampler only.
use super::endpoint::{self, Port};
use crate::Repository;
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

#[derive(clap::Args)]
pub(crate) struct Coverage {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Check exact intended bindings from stdin; print a private single-use receipt.
    Preview {
        #[arg(long, required_unless_present = "workers", conflicts_with = "workers")]
        solo: bool,
        #[arg(long)]
        workers: bool,
    },
    /// Apply a current preview using its receipt on stdin.
    Confirm,
}

impl Coverage {
    pub(crate) fn run(self, repo: &Repository) -> Result<()> {
        let mut bytes = Vec::new();
        io::stdin().take(65537).read_to_end(&mut bytes)?;
        ensure!((1..=65536).contains(&bytes.len()), "Invalid coverage input");
        let mut request = [0; 33];
        match self.action {
            Action::Preview { solo, .. } => {
                request[0] = if solo { b's' } else { b'w' };
                request[1..].copy_from_slice(&Sha256::digest(bytes));
            }
            Action::Confirm => {
                request[0] = b'c';
                let hex = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
                ensure!(
                    hex.len() == 64 && hex.iter().all(u8::is_ascii_hexdigit),
                    "Invalid receipt"
                );
                for (out, pair) in request[1..].iter_mut().zip(hex.chunks_exact(2)) {
                    *out = u8::from_str_radix(std::str::from_utf8(pair)?, 16)?;
                }
            }
        }
        let mut stream = endpoint::control(repo)?;
        stream.set_read_timeout(Some(Duration::from_secs(8)))?;
        stream.set_write_timeout(Some(Duration::from_millis(100)))?;
        stream.write_all(&request)?;
        let mut reply = [0; 32];
        stream
            .read_exact(&mut reply)
            .map_err(|_| anyhow::anyhow!("Coverage not verified; check owner and preview again"))?;
        if request[0] == b'c' {
            ensure!(reply == [0; 32], "Invalid confirmation");
            println!("Coverage confirmed · observation only");
        } else {
            for byte in reply {
                print!("{byte:02x}");
            }
            println!();
        }
        Ok(())
    }
}

pub(crate) struct Request {
    stream: UnixStream,
    pub(crate) mode: u8,
    pub(crate) value: [u8; 32],
}

impl Request {
    pub(crate) fn next(port: &Port) -> Option<Self> {
        let (mut stream, _) = port.listener.accept().ok()?;
        port.verify().ok()?;
        stream.set_nonblocking(false).ok()?;
        let limit = Some(Duration::from_millis(50));
        let deadline = Instant::now() + Duration::from_millis(100);
        stream.set_write_timeout(limit).ok()?;
        let mut data = [0; 33];
        let mut remaining = &mut data[..];
        while !remaining.is_empty() {
            stream
                .set_read_timeout(Some(deadline.checked_duration_since(Instant::now())?))
                .ok()?;
            let count = stream.read(remaining).ok()?;
            if count == 0 {
                return None;
            }
            remaining = &mut remaining[count..];
        }
        Some(Self {
            stream,
            mode: data[0],
            value: data[1..].try_into().ok()?,
        })
    }

    pub(crate) fn reply(mut self, value: [u8; 32]) {
        let _ = self.stream.write_all(&value);
    }
}
