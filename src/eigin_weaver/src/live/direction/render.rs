//! Layout and content for each Goals & Plan screen.
mod round;

use super::state::{Direction, Mode};
use crate::live::view::clean;
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};
use round::{before, confirmation, proposal, status_label};

/// Draw Goals & Plan with the current review controls.
pub(in crate::live) fn draw(f: &mut Frame, d: &mut Direction) {
    if let Some(browser) = &mut d.progress
        && browser.draw(f, d.guide.is_some(), d.feedback)
    {
        return;
    }
    if let Some(entry) = d.guide {
        let missing = d.fallback.unwrap_or("No structured checkpoint");
        let keys = d.feedback.unwrap_or("f Feedback  ← Esc Goals & Plan");
        let text = format!("{}\n{missing}\n\n{keys}", entry.label());
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), f.area());
        return;
    }
    let area = f.area();
    let [title, body, actions, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let label = if d.progress.is_some() && d.mode == Mode::Home {
        "Goals & Plan · s Proposed"
    } else {
        "Weaver / Goals & Plan"
    };
    f.render_widget(Line::from(label).bold(), title);
    let (main, shortcuts) = d.footer();
    let message = if d.notice.is_empty() { main } else { &d.notice };
    f.render_widget(Line::from(clean(message)).bold(), actions);
    f.render_widget(Line::from(shortcuts), keys);
    let paragraph = Paragraph::new(d.content()).wrap(Wrap { trim: false });
    let overflow = paragraph
        .line_count(body.width)
        .saturating_sub(body.height as usize);
    let limit = u16::try_from(overflow).unwrap_or(u16::MAX);
    d.scroll = if d.composing() {
        limit
    } else {
        d.scroll.min(limit)
    };
    f.render_widget(paragraph.scroll((d.scroll, 0)), body);
}

type Lines = Vec<Line<'static>>;

fn heading(text: impl Into<String>) -> Line<'static> {
    Line::from(text.into()).bold()
}

fn field(label: &'static str, text: &str) -> Line<'static> {
    Line::from(vec![label.bold(), Span::raw(clean(text))])
}

impl Direction {
    fn footer(&self) -> (&'static str, &'static str) {
        match self.mode {
            Mode::Compose => ("Enter send to Orchestrator", "Esc back · draft kept"),
            Mode::Confirm => ("y Confirm wording only", "↑↓ Read · Esc cancel"),
            Mode::History | Mode::Full => ("↑↓ Scroll", "Esc Goals & Plan"),
            Mode::Home if self.failed || self.source.is_none() => {
                ("Discussion unavailable", "i Full  h History  m Plan  Esc")
            }
            Mode::Home if self.can_accept() => self.comparison_footer(),
            Mode::Home => (
                "> Enter Discuss   m Milestones",
                "i Full plan  h History  ↑↓ Esc",
            ),
        }
    }

    fn comparison_footer(&self) -> (&'static str, &'static str) {
        let action = if self.before {
            "→ Proposal   r Revise"
        } else {
            "← Before   r Revise   a Accept"
        };
        (action, "i Full  h History  m Plan ↑↓ Esc")
    }

    fn content(&self) -> Lines {
        match self.mode {
            Mode::Home => self.exchange(),
            Mode::Compose => {
                let mut lines = self.exchange();
                lines.extend([
                    Line::default(),
                    heading("Your feedback to Orchestrator"),
                    Line::from(format!("{}▏", clean(&self.draft))),
                ]);
                lines
            }
            Mode::History => self.history(),
            Mode::Full => self.direction(true),
            Mode::Confirm => self
                .confirming
                .as_ref()
                .map(confirmation)
                .unwrap_or_default(),
        }
    }

    fn direction(&self, full: bool) -> Lines {
        let Some(s) = &self.source else {
            return vec![heading(
                "Source unavailable. Check the track README and findings.",
            )];
        };
        let (base, version) = self.thread.baseline(s);
        let (label, why) = self.route_label(version, &s.why);
        let mut lines = vec![
            heading(label),
            field("Goal: ", &base.goal),
            field("Next: ", &base.next),
            field("Why: ", why),
        ];
        if full {
            lines.extend([
                Line::default(),
                field("Success: ", &s.success),
                Line::default(),
                heading("Suggested steps"),
                field("Then: ", &s.then),
                field("Later: ", &s.later),
                Line::default(),
                heading("What we learned"),
                Line::from(clean(&s.learned)),
            ]);
        }
        lines
    }

    fn route_label<'a>(&'a self, version: u64, suggestion: &'a str) -> (String, &'a str) {
        if version > 0
            && let Some(p) = self.thread.agreement().and_then(|r| r.proposal.as_ref())
        {
            return (format!("Agreed locally v{version}"), &p.reason);
        }
        ("Orchestrator suggestion".into(), suggestion)
    }

    fn exchange(&self) -> Lines {
        if self.failed {
            return vec![heading("Cannot read local discussion")];
        }
        let Some(r) = self.thread.latest() else {
            let mut lines = self.direction(false);
            lines.extend([
                Line::default(),
                Line::from(
                    "Discuss the goal or next step with Orchestrator. Changes stay local until Git review.",
                ),
            ]);
            return lines;
        };
        let mut lines = Vec::new();
        if self.stale() {
            lines.push(heading("Source changed · review and resubmit"));
        }
        let comparing = self.before && self.can_accept();
        if comparing {
            lines.push(before(r));
        } else {
            lines.push(heading(format!(
                "{} v{}",
                status_label(r.status),
                r.version
            )));
        }
        if let Some(text) = self.acknowledgment() {
            lines.push(field("Orchestrator: ", text));
        }
        lines.extend(proposal(r, comparing));
        lines.push(field("You asked: ", &r.feedback));
        if r.proposal.is_none() {
            lines.push(Line::default());
            lines.extend(self.direction(false));
        }
        lines
    }

    fn acknowledgment(&self) -> Option<&str> {
        if self.mode != Mode::Home || self.before {
            return None;
        }
        if !self.can_accept() {
            return None;
        }
        self.thread
            .latest()?
            .proposal
            .as_ref()?
            .acknowledgment
            .as_deref()
    }

    fn history(&self) -> Lines {
        let mut lines = vec![heading("Discussion history · newest first")];
        for r in self
            .thread
            .current
            .iter()
            .chain(self.thread.history.iter().rev())
        {
            lines.extend([
                Line::default(),
                heading(format!("v{} · {:?}", r.version, r.status)),
                field("You asked: ", &r.feedback),
                before(r),
                field("Goal: ", &r.base.goal),
                field("Next: ", &r.base.next),
            ]);
            if r.proposal.is_some() {
                lines.push(heading(status_label(r.status)));
                lines.extend(proposal(r, false));
            }
        }
        lines
    }
}
