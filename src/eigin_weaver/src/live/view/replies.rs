//! Keep the question and save boundary visible while long drafts scroll.
use super::{Model, row, text};
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};

pub(super) fn overlay(f: &mut Frame, a: Rect, m: &mut Model) -> bool {
    if let Some(q) = m.replies.editing.as_ref() {
        let draft = m.replies.drafts.get(q).map_or("", String::as_str);
        row(f, a, 0, text("Reply · local only").bold());
        row(f, a, 1, text(format!("{} / {}", q.track, q.task)));
        row(f, a, 2, text(q.prompt()));
        let notice = if m.reply_target() != Some(q) {
            "Changed · draft kept"
        } else {
            m.replies.notice
        };
        row(f, a, 3, text(notice));
        let body = Rect::new(a.x, a.y + 4, a.width, a.height.saturating_sub(5));
        let p = Paragraph::new(format!("> {draft}▏")).wrap(Wrap { trim: false });
        let scroll = offset(&p, body);
        f.render_widget(p.scroll((scroll, 0)), body);
        row(f, a, a.height - 1, text("Enter save  Esc keep until quit"));
        return true;
    }
    let Some(i) = m.replies.recovery else {
        return false;
    };
    let Some((q, draft)) = m.replies.drafts.iter().nth(i) else {
        return false;
    };
    row(
        f,
        a,
        0,
        text(format!(
            "Draft {}/{} · read only",
            i + 1,
            m.replies.drafts.len()
        ))
        .bold(),
    );
    let body = Rect::new(a.x, a.y + 1, a.width, a.height - 2);
    let content = format!(
        "{} / {} · rev {}\n{}\n\n{}",
        q.track,
        q.task,
        q.revision,
        q.prompt(),
        draft
    );
    let p = Paragraph::new(content).wrap(Wrap { trim: false });
    m.replies.scroll = m.replies.scroll.min(offset(&p, body));
    f.render_widget(p.scroll((m.replies.scroll, 0)), body);
    row(f, a, a.height - 1, text("←→ drafts  ↑↓ scroll  Esc back"));
    true
}

fn offset(p: &Paragraph<'_>, area: Rect) -> u16 {
    p.line_count(area.width)
        .saturating_sub(usize::from(area.height))
        .min(u16::MAX as usize) as u16
}
