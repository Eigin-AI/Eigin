//! Isolated recording evidence. A missing witness never means a new allowance.
use super::Signal;
use crate::private;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Witness {
    enrollment: String,
    workers: [u8; 32],
    attempts: Vec<Attempt>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Attempt {
    signal: Signal,
    reserved: i64,
    submitted: Option<i64>,
    working: Option<i64>,
}

impl Witness {
    pub(super) fn load(dir: &File) -> Result<Self> {
        let file = private::open_snapshot(dir)?.context("missing recording witness")?;
        let mut bytes = Vec::new();
        file.take(65537).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "oversize witness");
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn verify(&self, dir: &File) -> Result<()> {
        ensure!(*self == Self::load(dir)?, "recording witness changed");
        Ok(())
    }

    pub fn read(dir: &File, enrollment: &str, workers: [u8; 32]) -> Result<Self> {
        let book = Self::load(dir)?;
        ensure!(
            book.enrollment == enrollment && book.attempts.len() <= 128,
            "wrong witness"
        );
        ensure!(book.workers == workers, "worker assignment changed");
        let mut last = 0;
        for a in &book.attempts {
            ensure!(a.reserved >= last, "invalid reservation");
            let sent = a.submitted.context("reconcile uncertain delivery")?;
            ensure!(
                sent >= a.reserved && a.working.is_none_or(|t| t > sent),
                "invalid confirmation"
            );
            last = a.working.unwrap_or(sent);
        }
        Ok(book)
    }

    fn save(&self, dir: &File) -> Result<()> {
        let bytes = serde_json::to_vec(self)?;
        ensure!(bytes.len() <= 65536, "recording full");
        private::replace(dir, |f| f.write_all(&bytes))
    }

    pub fn contains(&self, signal: &Signal) -> bool {
        self.attempts.iter().any(|a| &a.signal == signal)
    }

    pub fn uptake(&mut self, dir: &File, observed: i64) -> Result<()> {
        let Some(a) = self.attempts.last_mut() else {
            return Ok(());
        };
        if a.signal != Signal::Idle || a.working.is_some() {
            return Ok(());
        }
        ensure!(
            a.submitted.is_some_and(|t| observed > t),
            "unverified uptake"
        );
        a.working = Some(observed);
        self.save(dir)
    }

    pub fn gate(&self, now: i64) -> Result<()> {
        let Some(a) = self.attempts.last() else {
            return Ok(());
        };
        let elapsed = now.saturating_sub(a.submitted.context("reconcile uncertain delivery")?);
        if a.signal == Signal::Idle {
            ensure!(a.working.is_some_and(|t| t <= now), "awaiting uptake");
            ensure!(elapsed >= 60000, "cooldown");
        } else {
            ensure!(elapsed > 120000, "cooldown");
        }
        Ok(())
    }

    pub fn reserve(&mut self, dir: &File, signal: Signal, now: i64) -> Result<()> {
        ensure!(self.attempts.len() < 128, "recording full");
        self.attempts.push(Attempt {
            signal,
            reserved: now,
            submitted: None,
            working: None,
        });
        self.save(dir)
    }

    pub fn confirm(&mut self, dir: &File, now: i64) -> Result<()> {
        let a = self.attempts.last_mut().context("missing reservation")?;
        ensure!(now >= a.reserved, "clock changed");
        a.submitted = Some(now);
        self.save(dir)
    }
}
