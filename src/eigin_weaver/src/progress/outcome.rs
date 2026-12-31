//! Authored review notes. Git identifies their source, not their author or validity.
use super::{Link, Plan, wording};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Outcome {
    summary: String,
    evidence_ref: String,
}

impl Outcome {
    pub(super) fn validate(&self) -> Result<()> {
        for text in [&self.summary, &self.evidence_ref] {
            wording(text)?;
            ensure!(text.len() <= 256, "Outcome fields must fit in 256 bytes");
        }
        Ok(())
    }

    fn lines(&self, source: &str) -> [String; 3] {
        [
            format!("{source} outcome"),
            format!("Review note: {}", self.summary),
            format!("Evidence ref: {}", self.evidence_ref),
        ]
    }
}

// Absence is valid for older plans. A present field must be a complete object.
pub(super) fn read<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Outcome>, D::Error> {
    Outcome::deserialize(input).map(Some)
}

impl Link {
    /// Display only explicit plan wording and its reference. Never resolve references.
    pub(crate) fn outcome_lines(&self) -> Option<[String; 3]> {
        let source = if self.committed_outcome {
            "Committed"
        } else {
            "Proposed"
        };
        self.reviewed_outcome
            .as_ref()
            .map(|note| note.lines(source))
    }
}

impl Plan {
    /// Mark only records actually read from the pinned HEAD.
    pub(super) fn committed_outcomes(&mut self, lines: &mut Vec<String>) {
        for item in &mut self.milestones {
            for task in &mut item.tasks {
                if let Some(record) = &task.reviewed_outcome {
                    task.committed_outcome = true;
                    context(lines, &item.title, &task.title);
                    lines.extend(record.lines("Committed"));
                }
            }
        }
    }

    /// Keep a matching review committed even if an unrelated part of the overlay changed.
    pub(super) fn compare_outcomes(&mut self, base: &Plan, lines: &mut Vec<String>) {
        for item in &mut self.milestones {
            for task in &mut item.tasks {
                let Some(outcome) = &task.reviewed_outcome else {
                    continue;
                };
                let previous = base.outcome(&item.id, &task.id);
                task.committed_outcome = previous == Some(outcome);
                context(lines, &item.title, &task.title);
                if let Some(old) = previous {
                    lines.extend(old.lines("Committed"));
                }
                if !task.committed_outcome {
                    lines.extend(outcome.lines("Proposed"));
                }
            }
        }
        self.removed_outcomes(base, lines);
    }

    fn outcome(&self, milestone: &str, task: &str) -> Option<&Outcome> {
        self.milestones
            .iter()
            .find(|m| m.id == milestone)?
            .tasks
            .iter()
            .find(|t| t.id == task)?
            .reviewed_outcome
            .as_ref()
    }

    fn removed_outcomes(&self, base: &Plan, lines: &mut Vec<String>) {
        for item in &base.milestones {
            for task in &item.tasks {
                if let Some(old) = &task.reviewed_outcome
                    && self.outcome(&item.id, &task.id).is_none()
                {
                    context(lines, &item.title, &task.title);
                    lines.extend(old.lines("Committed"));
                    lines.push("Proposed removal".into());
                }
            }
        }
    }
}

fn context(lines: &mut Vec<String>, milestone: &str, task: &str) {
    lines.push(format!("Milestone: {milestone}"));
    lines.push(format!("Task: {task}"));
}
