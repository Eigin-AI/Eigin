//! Bounded, payload-free diagnostics for shadow screening.
use crate::diagnostics::{
    DiagnosticLevel::Debug,
    DiagnosticPrivacy::{Private, Public},
    delivery,
};
use eigin_screening::{
    Assessment, CheckState, Coverage, Outcome,
    tool_result::{FieldFormat, PreparedPart},
};

// A large tool envelope must not trigger thousands of synchronous host callbacks.
const LIMIT: usize = 64;

pub(super) struct Batch {
    enabled: bool,
    parts: Vec<Part>,
}

struct Part {
    field: &'static str,
    format: FieldFormat,
    report: Assessment,
}

impl Batch {
    pub(super) fn new() -> Self {
        Self {
            enabled: delivery::enabled(Debug),
            parts: Vec::new(),
        }
    }

    pub(super) fn record(&mut self, part: &PreparedPart, report: Assessment) {
        if self.enabled && self.parts.len() < LIMIT {
            self.parts.push(Part {
                field: match part.id.as_str() {
                    "result.content" => "content",
                    "result.url" => "url",
                    "result.query" => "query",
                    _ => "other",
                },
                format: part.format,
                report,
            });
        }
    }

    pub(super) fn deliver(self, tool: &str, id: uuid::Uuid, count: usize) {
        if !self.enabled {
            return;
        }
        for (index, part) in self.parts.iter().enumerate() {
            part.emit(tool, id, (index + 1, count));
        }
        if count > LIMIT {
            delivery::emit(Debug, "screening", "Part diagnostics truncated", |event| {
                event.field("scan", Public, || id.to_string());
                event.field("omitted", Public, || (count - LIMIT).to_string());
                None
            });
        }
    }
}

impl Part {
    fn emit(&self, tool: &str, id: uuid::Uuid, (index, count): (usize, usize)) {
        delivery::emit(Debug, "screening", "Tool result assessment", |event| {
            event.field("scan", Public, || id.to_string());
            event.field("tool", Private, || tool.into());
            event.field("part", Public, || format!("{index}/{count}"));
            event.field("field", Public, || self.field.into());
            event.field("origin", Public, || {
                format!("{:?}", self.report.identity().provenance.origin)
            });
            event.field("format", Public, || format!("{:?}", self.format));
            self.evidence(event);
            None
        });
    }

    fn evidence(&self, event: &mut delivery::EventBuilder) {
        let report = &self.report;
        event.field("outcome", Public, || format!("{:?}", report.outcome()));
        event.field("coverage", Public, || coverage(report));
        event.field("rules", Public, || stage(report, false).into());
        event.field("classifier", Public, || stage(report, true).into());
        if let Some(finding) = report.first_finding() {
            event.field("finding", Public, || finding.reason.clone());
            if let Some(span) = &finding.span {
                event.field("span", Public, || format!("{}..{}", span.start, span.end));
            }
        }
    }
}

fn coverage(report: &Assessment) -> String {
    if let Some(reason) = report.incomplete_reason() {
        return format!("{reason:?}");
    }
    if report.outcome() == Outcome::Inconclusive {
        return "incomplete".into();
    }
    if let Coverage::Checks(checks) = report.coverage()
        && checks
            .iter()
            .any(|c| matches!(c.state, CheckState::Interrupted { .. }))
    {
        return "early_stop".into();
    }
    "complete".into()
}

fn stage(report: &Assessment, classifier: bool) -> &str {
    let Coverage::Checks(checks) = report.coverage() else {
        return "not_run";
    };
    let mut status = "not_applicable";
    for check in checks
        .iter()
        .filter(|c| (c.name == "classifier") == classifier)
    {
        match &check.state {
            CheckState::Completed(findings) if findings.is_empty() => status = "no_finding",
            CheckState::NotRun { .. } => return "not_run",
            CheckState::Interrupted { reason, findings } if findings.is_empty() => return reason,
            _ => return "flagged",
        }
    }
    status
}
