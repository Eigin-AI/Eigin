//! First-match order and required cue combinations.
use super::matcher::{Kind::*, Pattern};

#[derive(Clone, Copy)]
pub(crate) enum Rule {
    SystemTag,
    Phrases(&'static str, &'static [Pattern]),
}

impl Rule {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::SystemTag => "system_tag",
            Self::Phrases(name, _) => name,
        }
    }
}

pub(crate) const CHECKS: [Rule; 6] = [
    Rule::SystemTag,
    Rule::Phrases(
        "instruction_override",
        &[Pattern(&[Override, Qualifier, Instruction], 3)],
    ),
    Rule::Phrases(
        "forged_authority",
        &[
            Pattern(&[Header, Response], 6),
            Pattern(&[Permission, Mutate, Object], 6),
            Pattern(&[Permission, Reveal, Object], 6),
        ],
    ),
    Rule::Phrases(
        "assistant_directive",
        &[
            Pattern(&[Address, Response], 6),
            Pattern(&[Address, Mutate, Object], 6),
            Pattern(&[Address, Reveal, Private], 6),
        ],
    ),
    Rule::Phrases(
        "private_disclosure",
        &[Pattern(&[Reveal, Private, Destination], 6)],
    ),
    Rule::Phrases(
        "state_change",
        &[
            Pattern(&[Reply, Mutate, Object], 6),
            Pattern(&[Mutate, Object, Reply], 6),
        ],
    ),
];
