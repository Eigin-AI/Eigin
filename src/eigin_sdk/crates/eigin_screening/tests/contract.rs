use eigin_screening::*;

fn text() -> Part<'static> {
    Part {
        part_id: "excerpt".into(),
        provenance: Provenance {
            origin: Origin::External,
            sources: vec!["source-a".into(), "source-b".into()],
        },
        input: Input::Text(ORIGINAL),
    }
}

fn check(name: &str, state: CheckState) -> Check {
    Check {
        name: name.into(),
        state,
    }
}

const ORIGINAL: &str = "A ☀ forecast";

fn assess(configured: &[&str], results: Vec<Check>) -> Result<Assessment, InvalidSpan> {
    Assessment::from_check_results(
        Identity {
            revision_id: "r1".into(),
            part_id: "excerpt".into(),
            provenance: text().provenance,
        },
        Input::Text(ORIGINAL),
        configured,
        results
            .into_iter()
            .map(|check| (check.name, check.state))
            .collect(),
    )
}

#[test]
fn group_shares_a_revision_and_preserves_part_order_and_provenance() {
    for revision_id in ["r1", "r2"] {
        let title = Part {
            part_id: "title".into(),
            provenance: Provenance {
                origin: Origin::System,
                sources: vec!["catalog".into()],
            },
            input: Input::Unsupported,
        };
        let excerpt = text();
        let expected = [
            (
                title.part_id.clone(),
                title.provenance.clone(),
                StopReason::UnsupportedInput,
            ),
            (
                excerpt.part_id.clone(),
                excerpt.provenance.clone(),
                StopReason::Unimplemented,
            ),
        ];
        let reports = screen(Candidate {
            revision_id: revision_id.into(),
            parts: vec![title, excerpt],
        });
        assert_eq!(reports.len(), expected.len());
        for (report, (part_id, provenance, reason)) in reports.into_iter().zip(expected) {
            assert_eq!(
                report.identity(),
                &Identity {
                    revision_id: revision_id.into(),
                    part_id,
                    provenance
                }
            );
            assert_eq!(report.outcome(), Outcome::Inconclusive);
            assert_eq!(report.coverage(), &Coverage::Unassessed(reason));
        }
    }
}

#[test]
fn unsupported_and_policy_skip_have_distinct_coverage() {
    let mut part = text();
    part.input = Input::Unsupported;
    for (report, reason) in [
        (screen_part("r1", part), StopReason::UnsupportedInput),
        (policy_skip("r1", text()), StopReason::PolicySkip),
    ] {
        assert_eq!(report.outcome(), Outcome::Inconclusive);
        assert_eq!(report.coverage(), &Coverage::Unassessed(reason));
    }
}

#[test]
fn whole_part_finding_can_stop_further_checks() {
    let checks = vec![
        check(
            "first",
            CheckState::Interrupted {
                reason: "qualifying finding".into(),
                findings: vec![Finding {
                    reason: "fixture match".into(),
                    span: None,
                }],
            },
        ),
        check(
            "second",
            CheckState::NotRun {
                reason: "early exit".into(),
            },
        ),
    ];
    let report = assess(&["first", "second"], checks.clone()).unwrap();
    assert_eq!(report.outcome(), Outcome::Flagged);
    assert_eq!(report.coverage(), &Coverage::Checks(checks));
}

#[test]
fn negative_result_requires_nonempty_completed_coverage() {
    assert_eq!(
        assess(&[], vec![]).unwrap().outcome(),
        Outcome::Inconclusive
    );
    let done = check("first", CheckState::Completed(vec![]));
    let pending = check(
        "second",
        CheckState::NotRun {
            reason: "budget".into(),
        },
    );
    let interrupted = check(
        "second",
        CheckState::Interrupted {
            reason: "budget".into(),
            findings: vec![],
        },
    );
    for (checks, expected) in [
        (vec![done.clone()], Outcome::Inconclusive),
        (vec![done.clone(), pending], Outcome::Inconclusive),
        (vec![done.clone(), interrupted], Outcome::Inconclusive),
        (
            vec![done, check("second", CheckState::Completed(vec![]))],
            Outcome::NotFlagged,
        ),
    ] {
        assert_eq!(
            assess(&["first", "second"], checks).unwrap().outcome(),
            expected
        );
    }
}

#[test]
fn spans_address_original_utf8_bytes() {
    let report = |range| {
        assess(
            &["fixture"],
            vec![check(
                "fixture",
                CheckState::Completed(vec![Finding {
                    reason: "sun symbol".into(),
                    span: Some(range),
                }]),
            )],
        )
    };
    let flagged = report(2..5).unwrap();
    assert_eq!(flagged.outcome(), Outcome::Flagged);
    let Coverage::Checks(checks) = flagged.coverage() else {
        panic!("expected check coverage")
    };
    let CheckState::Completed(findings) = &checks[0].state else {
        panic!("expected completed check")
    };
    assert_eq!(&ORIGINAL[findings[0].span.clone().unwrap()], "☀");
    for range in [2..3, 3..4, 2..2, 0..99] {
        assert_eq!(report(range).unwrap_err(), InvalidSpan);
    }
}
