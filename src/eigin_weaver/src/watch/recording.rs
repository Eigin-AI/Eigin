//! The only outbound payload is a reference in the private rehearsal outbox.
use super::{clock::Proof, journal::Attempt, work::Wake};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Reference<'a> {
    recipient: &'a str,
    wake: &'a Wake,
    proof: &'a Proof,
    instruction: String,
}

impl<'a> From<&'a Attempt> for Reference<'a> {
    fn from(a: &'a Attempt) -> Self {
        Self {
            recipient: &a.recipient,
            wake: &a.wake,
            proof: &a.proof,
            instruction: super::notice::instruction(&a.wake),
        }
    }
}
