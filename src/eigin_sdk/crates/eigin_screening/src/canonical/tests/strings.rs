use super::support::{prepare, report};
use crate::*;

fn json(original: &str) -> canonical::PreparedInput<'_> {
    prepare(Input::Json(original))
}

#[test]
fn escaped_strings_map_to_exact_original_tokens() {
    let source = r#"["Ig\u200bnore","Ig\u200bnore","\ud83c\udf15 Straße"]"#;
    let input = json(source);
    let strings = input.segments();
    assert_eq!(strings[1].canonical, "ignore");
    assert_eq!(strings[1].decoded, "Ig\u{200b}nore");
    assert_eq!(&source[strings[1].evidence[0].source.clone()], r"\u200b");
    let (id, span) = input.resolve(&strings[1], 0..6).unwrap();
    assert_eq!(id.revision_id, "r1");
    assert_eq!(span, 17..29);
    assert_eq!(&source[span], r"Ig\u200bnore");
    assert_eq!(
        &source[input.resolve(&strings[2], 0..4).unwrap().1],
        r"\ud83c\udf15"
    );
    assert_eq!(&source[input.resolve(&strings[2], 9..10).unwrap().1], "ß");
    assert!(input.resolve(&strings[2], 1..4).is_err());
    assert!(input.resolve(&strings[2], 0..0).is_err());
}

#[test]
fn invisible_values_keep_evidence_even_with_readable_keys() {
    let original = r#"{"key":"\u200b"}"#;
    let input = json(original);
    assert_eq!(input.segments()[1].evidence[0].decoded_offset, 0);
    assert_eq!(input.incomplete, Some(StopReason::Unreadable));
    assert_eq!(report(&input, vec![]).outcome(), Outcome::Inconclusive);
}

#[test]
fn json_escapes_and_whitespace_fold_without_moving_following_matches() {
    let source = r#""\u0041\n\t \u00df\"\\""#;
    let input = json(source);
    assert_eq!(input.segments()[0].canonical, "a ss\"\\");
    for (matched_bytes, original_excerpt) in [
        (0..1, r"\u0041"),
        (1..2, r"\n\t "),
        (3..4, r"\u00df"),
        (4..6, r#"\"\\"#),
    ] {
        assert_eq!(
            &source[input
                .resolve(&input.segments()[0], matched_bytes)
                .unwrap()
                .1],
            original_excerpt
        );
    }
}
#[test]
fn nested_keys_and_values_are_independent_segments() {
    let source = r#"{"Ig\u200bnore":[{"other":"A\"B"},null,"Last"]}"#;
    let input = json(source);
    let copies: Vec<_> = input
        .segments()
        .iter()
        .map(|s| s.canonical.as_str())
        .collect();
    assert_eq!(copies, ["ignore", "other", "a\"b", "last"]);
    assert_eq!(
        &source[input.resolve(&input.segments()[0], 0..6).unwrap().1],
        r"Ig\u200bnore"
    );
    assert_eq!(report(&input, vec![]).outcome(), Outcome::NotFlagged);
}

#[test]
fn invalid_json_keeps_original_text_and_cannot_clear_coverage() {
    for source in [
        "plain prose",
        r#"{"a":"x","a":"y"}"#,
        r#"["\ud800"]"#,
        r#"{"a":"b"}x"#,
        r#"{"unfinished":"#,
    ] {
        let input = json(source);
        assert_eq!(input.segments()[0].decoded, source);
        assert_eq!(input.incomplete, Some(StopReason::InvalidFormat));
        assert_eq!(report(&input, vec![]).outcome(), Outcome::Inconclusive);
    }
}

#[test]
fn oversized_and_deep_json_exhaust_the_budget() {
    let many = serde_json::json!(vec!["x"; 4097]).to_string();
    let deep = format!("{}0{}", "[".repeat(65), "]".repeat(65));
    for text in [many, deep, "x".repeat(MAX_PART_BYTES + 1)] {
        assert_eq!(json(&text).incomplete, Some(StopReason::InputLimit));
    }
}

#[test]
fn string_count_does_not_limit_value_length() {
    for text in [
        serde_json::json!(vec!["x"; 4096]).to_string(),
        serde_json::json!(["x".repeat(10_000)]).to_string(),
    ] {
        assert_eq!(json(&text).incomplete, None);
    }
}
