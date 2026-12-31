//! Compare authored plan fields by stable ID. Local duty observations are never inputs.
use super::{
    Link, Milestone, Plan,
    head::{self, Head},
};
use crate::Repository;

pub(crate) struct Preview {
    pub label: &'static str,
    pub lines: Vec<String>,
}

impl Preview {
    /// Resolve the selected overlay or fall back to the committed plan without installing it.
    pub fn read(repo: &Repository, overlay: Option<Plan>) -> (Option<Plan>, Self) {
        let preview = match head::read(repo) {
            Head::Missing => Self {
                label: "No structured checkpoint",
                lines: overlay.as_ref().map(first_checkpoint).unwrap_or_default(),
            },
            Head::Unreadable => Self {
                label: "Checkpoint unreadable",
                lines: vec!["Cannot compare with HEAD.".into()],
            },
            Head::Found(id, base) => return Self::compare(id, base, overlay),
        };
        (overlay, preview)
    }

    fn compare(id: String, base: Plan, overlay: Option<Plan>) -> (Option<Plan>, Self) {
        let mut lines = vec![format!("Local HEAD · {}", &id[..12])];
        let (plan, label) = match overlay {
            None => {
                let mut plan = base;
                plan.committed_outcomes(&mut lines);
                (plan, "Committed at HEAD")
            }
            Some(mut local) => {
                let edits = changes(&base, &local);
                local.compare_outcomes(&base, &mut lines);
                let label = if edits.is_empty() {
                    "Matches HEAD"
                } else {
                    "Local differences"
                };
                lines.extend(edits);
                (local, label)
            }
        };
        (Some(plan), Self { label, lines })
    }
}

// Show the authored proposal, never the runtime observations joined to its links.
fn first_checkpoint(plan: &Plan) -> Vec<String> {
    let mut lines = vec![
        "First checkpoint preview".into(),
        "Proposal only · read-only".into(),
        format!("Focus: {}", focus(plan)),
        String::new(),
    ];
    lines.push(format!(
        "Goal: {}",
        plan.goal.as_deref().unwrap_or("Not provided")
    ));
    lines.extend(proposed_constraints(plan.constraints.as_deref()));
    lines.extend(["Proposed strategy".into(), plan.proposed_strategy.clone()]);
    for item in &plan.milestones {
        lines.push(String::new());
        lines.push(format!("Milestone: {}", item.title));
        for task in &item.tasks {
            lines.push(format!("Task: {}", task.title));
            if let Some(outcome) = task.outcome_lines() {
                lines.extend(outcome);
            }
            lines.extend(task.evidence.iter().map(|note| format!("Note: {note}")));
        }
        lines.extend(
            item.remaining
                .iter()
                .map(|text| format!("Remaining: {text}")),
        );
    }
    lines.extend([
        String::new(),
        "Outside this preview".into(),
        "Accepted direction stays in Goals & Plan.".into(),
        "Local task results stay in Finished.".into(),
        "Task status and drafts are omitted.".into(),
        "Replies and receipts stay private.".into(),
    ]);
    lines
}

fn proposed_constraints(values: Option<&[String]>) -> Vec<String> {
    match values {
        None => vec!["Constraints: Not provided".into()],
        Some([]) => vec!["Constraints: None listed".into()],
        Some(items) => std::iter::once("Constraints:".into())
            .chain(items.iter().map(|text| format!("• {text}")))
            .collect(),
    }
}

fn changes(before: &Plan, after: &Plan) -> Vec<String> {
    let mut lines = Vec::new();
    direction(&mut lines, before, after);
    if before.focus != after.focus {
        lines.push(format!("Focus: {} → {}", focus(before), focus(after)));
    }
    let old = &before.milestones;
    let new = &after.milestones;
    lines.extend(order("Milestone order", old, new, |m| (&m.id, &m.title)));
    for item in old
        .iter()
        .filter(|item| !new.iter().any(|m| m.id == item.id))
    {
        whole(&mut lines, item, "Removed", "−");
    }
    for item in new {
        match old.iter().find(|m| m.id == item.id) {
            None => whole(&mut lines, item, "Added", "+"),
            Some(previous) => milestone(&mut lines, previous, item),
        }
    }
    lines
}

fn direction(lines: &mut Vec<String>, before: &Plan, after: &Plan) {
    match (&before.goal, &after.goal) {
        (Some(old), Some(new)) => field(lines, "Goal", old, new),
        (Some(old), None) => lines.push(format!("− Goal: {old}")),
        (None, Some(new)) => lines.push(format!("+ Goal: {new}")),
        _ => (),
    }
    match (&before.constraints, &after.constraints) {
        (Some(old), Some(new)) => list(lines, "Constraints", old, new),
        (Some(old), None) => constraints(lines, "−", old),
        (None, Some(new)) => constraints(lines, "+", new),
        _ => (),
    }
    field(
        lines,
        "Strategy",
        &before.proposed_strategy,
        &after.proposed_strategy,
    );
}

fn constraints(lines: &mut Vec<String>, sign: &str, values: &[String]) {
    lines.push(format!("{sign} Constraints ({})", values.len()));
    lines.extend(values.iter().map(|text| format!("{sign} {text}")));
}

fn whole(lines: &mut Vec<String>, item: &Milestone, action: &str, sign: &str) {
    lines.push(format!("{action} milestone: {}", item.title));
    for text in &item.remaining {
        lines.push(format!("{sign} Remaining: {text}"));
    }
    for task in &item.tasks {
        link(lines, task, sign);
    }
}

fn link(lines: &mut Vec<String>, task: &Link, sign: &str) {
    let action = if sign == "+" { "Linked" } else { "Unlinked" };
    lines.push(format!("{action} task: {}", task.title));
    for note in &task.evidence {
        lines.push(format!("{sign} Note: {note}"));
    }
}

fn focus(plan: &Plan) -> &str {
    plan.milestones
        .iter()
        .find(|m| m.id == plan.focus)
        .map_or("", |m| &m.title)
}

fn milestone(lines: &mut Vec<String>, before: &Milestone, after: &Milestone) {
    let mut edits = Vec::new();
    field(&mut edits, "Title", &before.title, &after.title);
    list(
        &mut edits,
        "Remaining work",
        &before.remaining,
        &after.remaining,
    );
    edits.extend(order("Task order", &before.tasks, &after.tasks, |t| {
        (&t.id, &t.title)
    }));
    for task in &before.tasks {
        if !after.tasks.iter().any(|t| t.id == task.id) {
            link(&mut edits, task, "−");
        }
    }
    for task in &after.tasks {
        let Some(old) = before.tasks.iter().find(|t| t.id == task.id) else {
            link(&mut edits, task, "+");
            continue;
        };
        field(&mut edits, "Task title", &old.title, &task.title);
        if old.reviewed_outcome != task.reviewed_outcome {
            edits.push(format!("Outcome changed: {}", task.title));
        }
        if old.evidence != task.evidence {
            list(
                &mut edits,
                &format!("Notes: {}", task.title),
                &old.evidence,
                &task.evidence,
            );
        }
    }
    if !edits.is_empty() {
        lines.push(format!("Milestone: {}", after.title));
        lines.extend(edits);
    }
}

fn field(lines: &mut Vec<String>, name: &str, old: &str, new: &str) {
    if old != new {
        lines.extend([format!("{name}:"), format!("− {old}"), format!("+ {new}")]);
    }
}

fn list(lines: &mut Vec<String>, name: &str, old: &[String], new: &[String]) {
    if old == new {
        return;
    }
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    lines.push(format!("{name}:"));
    lines.extend(
        old[start..old.len() - end]
            .iter()
            .map(|value| format!("− {value}")),
    );
    lines.extend(
        new[start..new.len() - end]
            .iter()
            .map(|value| format!("+ {value}")),
    );
}

fn order<T>(
    name: &str,
    old: &[T],
    new: &[T],
    key: impl Fn(&T) -> (&String, &String),
) -> Option<String> {
    let common = |items: &[T], others: &[T]| {
        items
            .iter()
            .filter(|item| others.iter().any(|other| key(item).0 == key(other).0))
            .map(|item| key(item).0.clone())
            .collect::<Vec<_>>()
    };
    if common(old, new) == common(new, old) {
        return None;
    }
    let titles = new
        .iter()
        .map(|item| key(item).1.as_str())
        .collect::<Vec<_>>();
    Some(format!("{name}: {}", titles.join(" → ")))
}
