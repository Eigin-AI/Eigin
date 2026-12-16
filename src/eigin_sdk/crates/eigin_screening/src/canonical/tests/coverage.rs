use super::support::{prepare, report};
use crate::*;

#[test]
fn completed_checks_cannot_clear_incomplete_input() {
    let text = "partial text";
    let large = "a".repeat(MAX_PART_BYTES + 1);
    for input in [
        Input::Unsupported,
        Input::Text(""),
        Input::Text("\u{202e}"),
        Input::Text(&large),
        Input::Fallback(text),
    ] {
        let result = report(&prepare(input), vec![]);
        assert!(result.incomplete_reason().is_some());
        assert_eq!(result.outcome(), Outcome::Inconclusive);
    }
    let partial = prepare(Input::Fallback(text));
    assert_eq!(
        report(
            &partial,
            vec![Finding {
                reason: "example".into(),
                span: Some(0..7)
            }]
        )
        .outcome(),
        Outcome::Flagged
    );
}

#[test]
fn only_the_supplied_excerpt_needs_to_be_fully_checked() {
    use tool_result::{Field, FieldFormat, Policy};
    let excerpt = r#"{"title":"Partial"#;
    let envelope =
        serde_json::json!({"result":{"content":excerpt},"warnings":["Content truncated."]})
            .to_string();
    let policy = Policy {
        fields: vec![Field {
            format: FieldFormat::PlainText,
            name: "content".into(),
            origin: Origin::External,
            sources: vec![],
        }],
        error_origin: None,
    };
    let result = tool_result::prepare(&envelope, false, Some(&policy));
    let input = prepare(result.parts[0].input());
    assert_eq!(input.segments()[0].decoded, excerpt);
    assert_eq!(report(&input, vec![]).outcome(), Outcome::NotFlagged);

    let interrupted = CheckState::Interrupted {
        reason: "budget".into(),
        findings: vec![],
    };
    let partial = Assessment::from_prepared(
        &input,
        &["example"],
        [("example".into(), interrupted)].into(),
    )
    .unwrap();
    assert_eq!(partial.outcome(), Outcome::Inconclusive);
}
