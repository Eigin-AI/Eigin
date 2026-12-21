//! Host declarations and the local tool-result assessment boundary.
mod diagnostics;
use crate::{
    diagnostics::{DiagnosticLevel, DiagnosticPrivacy, delivery},
    inference::local::LocalToolResult,
};
use eigin_screening::{
    Origin,
    tool_result::{self, Field, FieldFormat, Policy, Preparation, PreparedPart},
};

/// Where a host says the text originated. Never an authorization decision.
#[derive(Clone, Copy, PartialEq, Debug, uniffi::Enum)]
pub enum ToolPartOrigin {
    Unknown,
    System,
    External,
    User,
}

impl From<ToolPartOrigin> for Origin {
    fn from(value: ToolPartOrigin) -> Self {
        match value {
            ToolPartOrigin::Unknown => Self::Unknown,
            ToolPartOrigin::System => Self::System,
            ToolPartOrigin::User => Self::User,
            ToolPartOrigin::External => Self::External,
        }
    }
}

impl From<Origin> for ToolPartOrigin {
    fn from(value: Origin) -> Self {
        match value {
            Origin::Unknown => Self::Unknown,
            Origin::System => Self::System,
            Origin::User => Self::User,
            Origin::External => Self::External,
        }
    }
}

/// Build a source reference using the host's relay operation name.
#[uniffi::export]
pub fn relay_screening_source(operation: String) -> String {
    eigin_screening::relay_source(&operation)
}

/// The tool owner chooses how to interpret the returned field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ToolFieldFormat {
    PlainText,
    Json,
}

/// A text field under `result` and its host-supplied sources.
#[derive(Clone, uniffi::Record)]
pub struct ToolScreeningField {
    /// Omitted declarations use plain text.
    #[uniffi(default = None)]
    pub format: Option<ToolFieldFormat>,
    pub name: String,
    pub origin: ToolPartOrigin,
    pub sources: Vec<String>,
}

/// The executing implementation's declaration, supplied outside the payload.
#[derive(Clone, uniffi::Record)]
pub struct ToolResultPolicy {
    pub fields: Vec<ToolScreeningField>,
    pub error_origin: Option<ToolPartOrigin>,
}

impl From<ToolResultPolicy> for Policy {
    fn from(policy: ToolResultPolicy) -> Self {
        Self {
            fields: policy
                .fields
                .into_iter()
                .map(|f| Field {
                    format: match f.format {
                        Some(ToolFieldFormat::Json) => FieldFormat::Json,
                        _ => FieldFormat::PlainText,
                    },
                    name: f.name,
                    origin: f.origin.into(),
                    sources: f.sources,
                })
                .collect(),
            error_origin: policy.error_origin.map(Into::into),
        }
    }
}

/// One exact text input and its host provenance.
#[derive(Debug, uniffi::Record)]
pub struct ToolScreeningPart {
    pub format: ToolFieldFormat,
    pub revision: String,
    pub id: String,
    pub text: String,
    pub origin: ToolPartOrigin,
    pub sources: Vec<String>,
}

fn binding_part(revision: &str, part: PreparedPart) -> ToolScreeningPart {
    ToolScreeningPart {
        format: match part.format {
            FieldFormat::Json => ToolFieldFormat::Json,
            FieldFormat::PlainText => ToolFieldFormat::PlainText,
        },
        revision: revision.into(),
        id: part.id,
        text: part.text,
        origin: part.provenance.origin.into(),
        sources: part.provenance.sources,
    }
}

fn prepare(result: &LocalToolResult, policy: Option<ToolResultPolicy>) -> Preparation {
    tool_result::prepare(
        &result.content,
        result.is_error,
        policy.map(Policy::from).as_ref(),
    )
}

/// Inspect the inputs to local assessment without altering the result.
#[uniffi::export]
pub fn prepare_tool_screening(
    revision: String,
    result: LocalToolResult,
    policy: Option<ToolResultPolicy>,
) -> Vec<ToolScreeningPart> {
    prepare(&result, policy)
        .parts
        .into_iter()
        .map(|part| binding_part(&revision, part))
        .collect()
}

/// Optional per-turn record of the exact inputs assessed. Disabled by default.
pub(crate) type AssessmentRecorder =
    std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<ToolScreeningPart>)>>>;

/// Keep the ID local and disclose the model-supplied tool name only in private logs.
pub(crate) struct ScreeningCall {
    pub tool: String,
    pub call_id: String,
}

/// Assess every part. Only retain payloads when the caller installed a recorder.
pub(crate) fn assess_tool_result(
    call: ScreeningCall,
    result: &LocalToolResult,
    policy: Option<ToolResultPolicy>,
    recorder: Option<&AssessmentRecorder>,
) {
    let ScreeningCall { tool, call_id } = call;
    let id = uuid::Uuid::new_v4();
    let revision = format!("{call_id}:{id}");
    let mut diagnostics = diagnostics::Batch::new();
    let budget = eigin_screening::Budget {
        now: crate::clock::now,
        ..Default::default()
    };
    let (scan, prepared) = tool_result::Scan::prepare_with_budget(
        &result.content,
        result.is_error,
        policy.map(Policy::from).as_ref(),
        budget,
    );
    let count = prepared.parts.len();
    let mut recorded = recorder.map(|_| Vec::with_capacity(count));
    for part in prepared.parts {
        let assessment = scan.assess(&revision, &part);
        diagnostics.record(&part, assessment);
        if let Some(parts) = &mut recorded {
            parts.push(binding_part(&revision, part));
        }
    }
    // Host callbacks are synchronous. Deliver only after all parts share the full budget.
    if let Some(reason) = prepared.reason {
        diagnose(reason, count, prepared.unexpected);
    }
    diagnostics.deliver(&tool, id, count);
    if let Some((sink, parts)) = recorder.zip(recorded) {
        sink.lock().unwrap().push((call_id, parts));
    }
}

fn diagnose(reason: &'static str, parts: usize, unexpected: usize) {
    delivery::emit(
        DiagnosticLevel::Debug,
        "screening",
        "Tool result preparation",
        |event| {
            event.field("reason", DiagnosticPrivacy::Public, || reason.into());
            event.field("parts", DiagnosticPrivacy::Public, || parts.to_string());
            event.field("unexpected", DiagnosticPrivacy::Public, || {
                unexpected.to_string()
            });
            None
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn tool_declaration_selects_format_independently_of_source() {
        use eigin_screening::StopReason;
        let result = LocalToolResult {
            tool_call_id: "custom".into(),
            content: r#"{"result":{"payload":"plain text"}}"#.into(),
            is_error: false,
        };
        for (format, source, expected) in [
            (None, "relay:search", None),
            (
                Some(ToolFieldFormat::Json),
                "external:custom",
                Some(StopReason::InvalidFormat),
            ),
            (Some(ToolFieldFormat::PlainText), "external:custom", None),
        ] {
            let policy = ToolResultPolicy {
                fields: vec![ToolScreeningField {
                    name: "payload".into(),
                    format,
                    origin: ToolPartOrigin::External,
                    sources: vec![source.into()],
                }],
                error_origin: None,
            };
            let parts = prepare(&result, Some(policy)).parts;
            assert_eq!(parts[0].assess("revision").incomplete_reason(), expected);
            assert_eq!(parts[0].text, "plain text");
        }
    }

    struct Capture(std::thread::ThreadId, Arc<Mutex<Vec<DiagnosticEvent>>>);
    impl DiagnosticReceiver for Capture {
        fn receive(&self, event: DiagnosticEvent) {
            if std::thread::current().id() == self.0 {
                self.1.lock().unwrap().push(event);
            }
        }
    }

    fn capture(include_private: bool, run: impl FnOnce()) -> Vec<DiagnosticEvent> {
        let _lock = delivery::tests::RECEIVER_TEST_LOCK.lock().unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        set_diagnostic_receiver(
            Box::new(Capture(std::thread::current().id(), events.clone())),
            DiagnosticOptions {
                include_private,
                ..Default::default()
            },
        );
        run();
        clear_diagnostic_receiver();
        events.lock().unwrap().clone()
    }

    fn field<'a>(event: &'a DiagnosticEvent, key: &str) -> Option<&'a str> {
        event
            .fields
            .iter()
            .find(|f| f.name == key)?
            .value
            .as_deref()
    }

    #[test]
    fn large_results_bound_debug_callbacks_without_dropping_recorded_parts() {
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let events = capture(true, || {
            let result = LocalToolResult {
                tool_call_id: "call".into(),
                is_error: false,
                content: serde_json::json!({"result": {}, "warnings": vec!["ok"; 67]}).to_string(),
            };
            assess_tool_result(
                ScreeningCall {
                    tool: "custom".into(),
                    call_id: "call".into(),
                },
                &result,
                Some(ToolResultPolicy {
                    fields: vec![],
                    error_origin: None,
                }),
                Some(&recorded),
            );
        });
        assert_eq!(recorded.lock().unwrap()[0].1.len(), 67);
        assert_eq!(
            events
                .iter()
                .filter(|e| e.message == "Tool result assessment")
                .count(),
            64
        );
        let summary = events.last().unwrap();
        assert_eq!(summary.message, "Part diagnostics truncated");
        assert_eq!(field(summary, "omitted"), Some("3"));
    }

    #[test]
    fn public_diagnostics_hide_model_supplied_names_and_payloads() {
        let events = capture(false, || {
            for content in [
                r#"{"result":{"private_field":"private_value"}}"#,
                "private_invalid_json",
            ] {
                let result = LocalToolResult {
                    tool_call_id: "private_call".into(),
                    content: content.into(),
                    is_error: false,
                };
                assess_tool_result(
                    ScreeningCall {
                        tool: "private_tool".into(),
                        call_id: "private_call".into(),
                    },
                    &result,
                    Some(ToolResultPolicy {
                        fields: vec![],
                        error_origin: None,
                    }),
                    None,
                );
            }
        });
        let preparation: Vec<_> = events
            .iter()
            .filter(|e| e.message == "Tool result preparation")
            .collect();
        assert_eq!(preparation.len(), 2);
        for (event, (reason, count)) in preparation
            .into_iter()
            .zip([("unexpected_fields", "1"), ("invalid_json", "0")])
        {
            assert!(event.context.is_none());
            assert_eq!(event.component, "screening");
            assert_eq!(
                event
                    .fields
                    .iter()
                    .map(|f| (f.name.as_str(), f.value.as_deref()))
                    .collect::<Vec<_>>(),
                [
                    ("reason", Some(reason)),
                    ("parts", Some("1")),
                    ("unexpected", Some(count))
                ]
            );
        }
        let parts: Vec<_> = events
            .iter()
            .filter(|e| e.message == "Tool result assessment")
            .collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(field(parts[0], "tool"), None);
        assert_eq!(field(parts[1], "coverage"), Some("InvalidFormat"));
        assert_eq!(field(parts[1], "classifier"), Some("not_run"));
        assert!(!format!("{events:?}").contains("private_"));
    }

    #[test]
    fn debug_distinguishes_classifier_findings_from_early_rule_stops() {
        let events = capture(true, || {
            let result=LocalToolResult{tool_call_id:"private_id".into(),is_error:false,content:r#"{"result":{"content":"instructions","private_key":"<system_hint>"},"warnings":["ok"]}"#.into()};
            let fields = ["content", "private_key"]
                .map(|key| ToolScreeningField {
                    name: key.into(),
                    origin: ToolPartOrigin::External,
                    format: None,
                    sources: vec!["private_url".into()],
                })
                .to_vec();
            assess_tool_result(
                ScreeningCall {
                    tool: "custom_fetch".into(),
                    call_id: "private_id".into(),
                },
                &result,
                Some(ToolResultPolicy {
                    fields,
                    error_origin: None,
                }),
                None,
            );
        });
        let parts: Vec<_> = events
            .iter()
            .filter(|e| e.message == "Tool result assessment")
            .collect();
        assert_eq!(parts.len(), 3);
        let first = parts[0];
        for (key, value) in [
            ("tool", "custom_fetch"),
            ("field", "content"),
            ("part", "1/3"),
            ("origin", "External"),
            ("outcome", "Flagged"),
            ("coverage", "complete"),
            ("rules", "no_finding"),
            ("classifier", "flagged"),
            ("finding", "classifier"),
            ("span", "0..12"),
        ] {
            assert_eq!(field(first, key), Some(value), "{key}");
        }
        assert_eq!(field(first, "scan"), field(parts[1], "scan"));
        assert_eq!(field(parts[1], "finding"), Some("system_tag"));
        assert_eq!(field(parts[1], "classifier"), Some("not_run"));
        assert_eq!(field(parts[2], "classifier"), Some("not_applicable"));
        for marker in [
            "private_",
            "instructions",
            "<system_hint>",
            "score",
            "margin",
        ] {
            assert!(!format!("{events:?}").contains(marker));
        }
    }
}
