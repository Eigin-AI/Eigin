//! Host declarations and the local tool-result assessment boundary.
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

/// Assess every part. Only retain payloads when the caller installed a recorder.
pub(crate) fn assess_tool_result(
    call_id: String,
    result: &LocalToolResult,
    policy: Option<ToolResultPolicy>,
    recorder: Option<&AssessmentRecorder>,
) {
    let revision = format!("{}:{}", call_id, uuid::Uuid::new_v4());
    let budget = eigin_screening::Budget {
        now: crate::clock::now,
        total: std::time::Duration::from_millis(100),
        per_part: std::time::Duration::from_millis(50),
    };
    let (scan, prepared) = tool_result::Scan::prepare_with_budget(
        &result.content,
        result.is_error,
        policy.map(Policy::from).as_ref(),
        budget,
    );
    if let Some(reason) = prepared.reason {
        diagnose(reason, prepared.parts.len(), prepared.unexpected);
    }
    let mut recorded = recorder.map(|_| Vec::with_capacity(prepared.parts.len()));
    for part in prepared.parts {
        let assessment = scan.assess(&revision, &part);
        if let Some(parts) = &mut recorded {
            parts.push(binding_part(&assessment.identity().revision_id, part));
        }
    }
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

    #[test]
    fn diagnostics_only_disclose_reason_and_counts() {
        let _lock = delivery::tests::RECEIVER_TEST_LOCK.lock().unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        set_diagnostic_receiver(
            Box::new(Capture(std::thread::current().id(), events.clone())),
            DiagnosticOptions {
                include_private: true,
                ..Default::default()
            },
        );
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
                "private_call".into(),
                &result,
                Some(ToolResultPolicy {
                    fields: vec![],
                    error_origin: None,
                }),
                None,
            );
        }
        clear_diagnostic_receiver();
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 2);
        for (event, (reason, count)) in events
            .iter()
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
        assert!(!format!("{events:?}").contains("private_"));
    }
}
