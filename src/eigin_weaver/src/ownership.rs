//! Read-only checks shared by the MR explanation and the simulated ownership boundary.
use anyhow::{Context, Result, ensure};

pub(crate) const PROJECT: &str = "code.eigin.ai/dev/eigin";
pub(crate) const ORIGIN: &str = "https://code.eigin.ai/dev/eigin.git";

pub(crate) fn full_id(sha: &str) -> Result<()> {
    ensure!(
        sha.len() == 40
            && sha.bytes().all(|c| c.is_ascii_hexdigit())
            && sha.bytes().any(|c| c != b'0'),
        "full commit ID required"
    );
    Ok(())
}

pub(crate) struct Scope<'a> {
    pub open: bool,
    pub same_project: bool,
    pub origin_matches: bool,
    pub source: &'a str,
    pub target: &'a str,
    pub source_tip: &'a str,
    pub mr_head: Option<&'a str>,
}

impl Scope<'_> {
    pub fn verify(&self) -> Result<()> {
        ensure!(self.open, "MR is not open");
        ensure!(self.same_project, "wrong MR project");
        ensure!(self.origin_matches, "wrong origin");
        ensure!(
            self.source != "main" && self.source != self.target,
            "protected or identical source"
        );
        full_id(self.source_tip)?;
        let head = self.mr_head.context("missing diff_refs.head_sha")?;
        ensure!(head == self.source_tip, "MR head drift");
        Ok(())
    }
}

pub(crate) struct Checkout<'a> {
    pub branch: &'a str,
    pub head: &'a str,
}

impl Checkout<'_> {
    pub fn verify(&self, source: &str, tip: &str) -> Result<()> {
        ensure!(self.branch == source, "wrong checked-out branch");
        ensure!(self.head == tip, "local HEAD drift");
        Ok(())
    }
}

pub(crate) fn unavailable() -> anyhow::Error {
    anyhow::anyhow!("independent authority unavailable")
}

pub(crate) fn refusal(reason: &anyhow::Error) -> String {
    format!("REFUSE: {reason}; Git execution denied")
}
