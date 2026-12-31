use crate::discussion::plain_text;
use eigin_weaver::{Cause, Delivery, Duty, Snapshot, State};
use serde::{Deserialize, Serialize};

/// Bind an answer to the exact source marker as well as the visible text.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Question {
    pub track: String,
    pub task: String,
    pub revision: u64,
    pub owner: String,
    pub question: String,
}

impl Question {
    pub fn from_duty(track: &str, duty: &Duty) -> Option<Self> {
        let pending = duty.progress.as_ref().and_then(|p| p.pending.as_ref());
        if matches!(duty.delivery, Delivery::Unknown)
            || matches!(pending.map(|n| &n.cause), Some(Cause::Event))
        {
            return None;
        }
        let (source, marker) = match &duty.state {
            State::Waiting(wait) => (&wait.event, "Daniel decision:"),
            State::Held { reason, .. } => (reason, "Needs input:"),
            _ => return None,
        };
        if source.strip_prefix(marker)?.trim().is_empty() {
            return None;
        }
        Some(Self {
            track: track.into(),
            task: duty.id.clone(),
            revision: duty.revision(),
            owner: duty.owner.clone(),
            question: source.clone(),
        })
    }

    pub fn prompt(&self) -> &str {
        self.question.split_once(':').map_or("", |(_, s)| s.trim())
    }

    pub fn preview(&self) -> &str {
        if self.editable() {
            self.prompt()
        } else {
            "Private text hidden · open task"
        }
    }

    pub fn editable(&self) -> bool {
        plain_text(&self.question)
            && plain_text(&self.owner)
            && !self.prompt().is_empty()
            && !private_text(&self.question)
            && !private_text(&self.owner)
    }

    pub(crate) fn current(&self, state: &Snapshot) -> bool {
        let current = state
            .duties
            .iter()
            .find(|d| d.id == self.task)
            .and_then(|d| Self::from_duty(&state.track, d));
        current.as_ref() == Some(self)
    }
}

pub(crate) fn private_text(value: &str) -> bool {
    value.contains('\\')
        || value.contains(".jsonl")
        || value.split_whitespace().any(|word| {
            word.trim_start_matches(['~', '(', '[', '\'', '"', '`'])
                .starts_with('/')
        })
}
