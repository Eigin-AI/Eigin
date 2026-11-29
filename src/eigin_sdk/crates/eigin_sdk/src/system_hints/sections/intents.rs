use crate::prompts::catalog::PromptCatalogError;
use crate::system_hints::{SystemHintProfile, render, text};
use unicode_segmentation::UnicodeSegmentation;

/// Calendar facts resolved by the domain's recurrence service in the user's timezone.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintIntentSchedule {
    pub next_local_day_offset: Option<i64>,
    pub previous_local_day_offset: Option<i64>,
}

/// Event time and calendar-component distance from the snapshot's evaluation time.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintIntentEvent {
    pub at: f64,
    pub calendar_days_from_now: i64,
}

/// A task's content and completion state.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintIntentTask {
    pub content: String,
    pub completed: bool,
}

/// Intent facts in the temporal order supplied by the intent domain.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintIntent {
    pub content: String,
    pub tasks: Vec<HintIntentTask>,
    pub events: Vec<HintIntentEvent>,
    pub schedules: Vec<HintIntentSchedule>,
}

/// Renders compact intent summaries and cues without owning recurrence or persistence.
pub fn intents_hint(
    intents: &[HintIntent],
    now: f64,
    profile: SystemHintProfile,
) -> Result<Option<String>, PromptCatalogError> {
    if intents.is_empty() {
        return Ok(None);
    }
    let mut lines = vec![];
    for intent in intents.iter().take(if profile == SystemHintProfile::Small {
        3
    } else {
        usize::MAX
    }) {
        let mut line = format!("- {}", summary(&intent.content, 90));
        let mut cues = vec![];
        let schedule = intent
            .schedules
            .iter()
            .find_map(|schedule| match schedule.next_local_day_offset {
                Some(0) => Some("scheduled today"),
                Some(1) => Some("scheduled tomorrow"),
                _ => None,
            })
            .or_else(|| {
                intent
                    .schedules
                    .iter()
                    .any(|s| s.previous_local_day_offset == Some(0))
                    .then_some("scheduled today")
            });
        if let Some(schedule) = schedule {
            cues.push(schedule.into());
        }
        if let Some(event) = intent
            .events
            .iter()
            .filter(|event| event.at >= now)
            .min_by(|a, b| a.at.total_cmp(&b.at))
        {
            cues.push(match event.calendar_days_from_now {
                0 => "today".into(),
                1 => "tomorrow".into(),
                days => format!("in {days} days"),
            });
        }
        let open = intent.tasks.iter().filter(|task| !task.completed).count();
        if open > 0 {
            cues.push(format!(
                "{open} open task{}",
                if open == 1 { "" } else { "s" }
            ));
        }
        if !cues.is_empty() {
            line.push_str(&format!(" ({})", cues.join(", ")));
        }
        if let Some(task) = intent.tasks.iter().find(|task| !task.completed) {
            line.push_str(&format!(
                ". Next: {}",
                text::truncate(&collapsed(&task.content), 50)
            ));
        }
        lines.push(line);
    }
    if profile == SystemHintProfile::Full {
        lines.push(render("active_intents_footer", &[])?);
    }
    Ok(Some(lines.join("\n")))
}

fn collapsed(value: &str) -> String {
    value
        .split(|c: char| c.is_whitespace() || c == '\u{200b}')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn summary(value: &str, limit: usize) -> String {
    let value = collapsed(value);
    let count = value.graphemes(true).count();
    if let Some((offset, end)) = value
        .grapheme_indices(true)
        .find(|(_, c)| [".", "!", "?"].contains(c))
    {
        let sentence = &value[..offset + end.len()];
        let length = sentence.graphemes(true).count();
        if length < count && length <= limit {
            return sentence.into();
        }
    }
    if count <= limit {
        return value;
    }
    if let Some((clause, _)) = value.split_once('—') {
        let clause = text::trim(clause);
        if !clause.is_empty() && clause.graphemes(true).count() <= limit {
            return clause.into();
        }
    }
    text::truncate(&value, limit)
}
