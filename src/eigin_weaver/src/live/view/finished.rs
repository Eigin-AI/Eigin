//! Browse saved results without inferring completion from worker activity.
use super::{Model, choice, row, text, window};
use ratatui::prelude::*;

pub(super) fn list(frame: &mut Frame, area: Rect, model: &Model) -> &'static str {
    let finished = &model.finished;
    if finished.items.is_empty() {
        row(frame, area, 2, text("No finished tasks"));
        return "Esc Tasks  q quit";
    }
    let height = usize::from(area.height.saturating_sub(1));
    let visible = window(finished.selected, finished.items.len(), height);
    for (line, i) in visible.enumerate() {
        let title = model.workers.title(&finished.items[i].id);
        row(
            frame,
            area,
            line as u16 + 1,
            choice(title, i == finished.selected),
        );
    }
    "↑↓ select  ↵ result  Esc Tasks q"
}

pub(super) fn result(model: &Model) -> Vec<String> {
    let Some(task) = model.finished.current() else {
        return Vec::new();
    };
    let evidence = task.progress.as_ref().and_then(|p| p.last.as_ref());
    let mut lines = vec![model.workers.title(&task.id).to_owned()];
    lines.extend(model.prior_ack(task));
    lines.push(evidence.map_or_else(
        || "No saved evidence".into(),
        |e| format!("Evidence: {}", e.reason),
    ));
    lines
}
