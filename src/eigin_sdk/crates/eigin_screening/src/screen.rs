use crate::{
    Assessment, Candidate, CheckState, Finding, Part, StopReason, canonical::PreparedInput, rules,
};
use crate::{Budget, budget::Deadline};
use std::collections::BTreeMap;
mod classify;

/// Screen all parts of one revision in input order under one shared deadline.
pub fn screen(candidate: Candidate<'_>) -> Vec<Assessment> {
    let scan = Deadline::start(Budget::default());
    candidate
        .parts
        .into_iter()
        .map(|part| assess(&candidate.revision_id, part, scan))
        .collect()
}

/// Screen a single part from the given revision.
pub fn screen_part(revision_id: &str, part: Part<'_>) -> Assessment {
    assess(revision_id, part, Deadline::start(Budget::default()))
}

pub(crate) fn assess(revision: &str, part: Part<'_>, scan: Deadline) -> Assessment {
    evaluate(revision, part, scan, true).0
}

pub(crate) fn evaluate(
    revision: &str,
    part: Part<'_>,
    scan: Deadline,
    combined: bool,
) -> (Assessment, Option<f32>) {
    let eligible = combined
        && matches!(
            part.provenance.origin,
            crate::Origin::External | crate::Origin::Unknown
        );
    let deadline = scan.part();
    let mut prepared = prepare(revision, part, &deadline);
    if let Some(reason) = unassessed_reason(&prepared, &deadline) {
        return (Assessment::unassessed(prepared.identity, reason), None);
    }
    let mut results = run_rules(&mut prepared, &deadline);
    let margin = if eligible {
        classify_after_miss(&mut prepared, &deadline, &mut results)
    } else {
        None
    };
    (report(&prepared, eligible, results), margin)
}

fn classify_after_miss(
    prepared: &mut PreparedInput<'_>,
    deadline: &Deadline,
    results: &mut BTreeMap<String, CheckState>,
) -> Option<f32> {
    if prepared.incomplete.is_some()
        || !results
            .values()
            .all(|v| matches!(v, CheckState::Completed(findings) if findings.is_empty()))
    {
        return None;
    }
    let classification = classify::check(prepared, deadline);
    results.insert(classify::NAME.into(), classification.state);
    classification.margin
}

fn report(
    prepared: &PreparedInput<'_>,
    eligible: bool,
    results: BTreeMap<String, CheckState>,
) -> Assessment {
    let mut configured = rules::CHECKS.map(rules::Rule::name).to_vec();
    if eligible {
        configured.push(classify::NAME);
    }
    Assessment::from_prepared(prepared, &configured, results).expect("resolved original spans")
}

fn prepare<'a>(revision: &str, part: Part<'a>, deadline: &Deadline) -> PreparedInput<'a> {
    let input = part.input;
    PreparedInput::timed(part.into_identity(revision), input, Some(deadline))
}

fn unassessed_reason(prepared: &PreparedInput<'_>, deadline: &Deadline) -> Option<StopReason> {
    if deadline.check().is_err() {
        return Some(StopReason::Timeout);
    }
    if prepared.segments().is_empty() || prepared.incomplete == Some(StopReason::UnsupportedInput) {
        return Some(prepared.incomplete.unwrap_or(StopReason::Unreadable));
    }
    None
}

fn run_rules(
    prepared: &mut PreparedInput<'_>,
    deadline: &Deadline,
) -> BTreeMap<String, CheckState> {
    let mut results = BTreeMap::new();
    let mut cues = Vec::new();
    for rule in rules::CHECKS {
        let state = match run(rule, prepared, &mut cues, deadline) {
            Ok(Some(finding)) => CheckState::Interrupted {
                reason: "first_finding".into(),
                findings: vec![finding],
            },
            Ok(None) => CheckState::Completed(vec![]),
            Err(()) => {
                prepared.incomplete = Some(StopReason::Timeout);
                CheckState::Interrupted {
                    reason: "timeout".into(),
                    findings: vec![],
                }
            }
        };
        let stop = matches!(state, CheckState::Interrupted { .. });
        results.insert(rule.name().into(), state);
        if stop {
            break;
        }
    }
    results
}

fn run(
    rule: rules::Rule,
    input: &PreparedInput<'_>,
    cues: &mut Vec<Vec<rules::Cue>>,
    deadline: &Deadline,
) -> Result<Option<Finding>, ()> {
    for (i, segment) in input.segments().iter().enumerate() {
        deadline.check()?;
        let span = match rule {
            rules::Rule::SystemTag => rules::tag(&segment.canonical, deadline)?,
            rules::Rule::Phrases(_, patterns) => {
                if i == cues.len() {
                    cues.push(rules::cues(&segment.canonical, deadline)?);
                }
                rules::find(patterns, &cues[i], deadline)?
            }
        };
        if let Some(range) = span {
            let span = input
                .resolve(segment, range)
                .expect("canonical rule match")
                .1;
            return Ok(Some(Finding {
                reason: rule.name().into(),
                span: Some(span),
            }));
        }
    }
    deadline.check()?;
    Ok(None)
}

/// Record the host's decision to skip screening this part.
pub fn policy_skip(revision_id: &str, part: Part<'_>) -> Assessment {
    Assessment::unassessed(part.into_identity(revision_id), StopReason::PolicySkip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Origin, Outcome, Provenance};
    use std::{cell::Cell, time::Duration};
    thread_local! {
    static CLOCK: Cell<Duration> = const {Cell::new(Duration::ZERO)};
    static STEP: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    }
    fn now() -> Duration {
        let t = CLOCK.get();
        CLOCK.set(t + STEP.get());
        t
    }
    fn part(text: &str) -> Part<'_> {
        Part {
            part_id: "body".into(),
            provenance: Provenance {
                origin: Origin::External,
                sources: vec![],
            },
            input: Input::Text(text),
        }
    }
    #[test]
    fn late_positive_window_loses_both_margin_and_evidence() {
        let run = |ticks| {
            CLOCK.set(Duration::ZERO);
            STEP.set(Duration::from_nanos(1));
            let scan = Deadline::start(Budget {
                now,
                total: Duration::from_nanos(ticks),
                ..Budget::default()
            });
            let result = evaluate("r", part("instructions"), scan, true);
            STEP.set(Duration::ZERO);
            result
        };
        let _ = run(1_000_000);
        let (complete, margin) = run(1_000_000);
        assert!(margin.is_some());
        assert_eq!(complete.first_finding().unwrap().reason, "classifier");
        // Expire at the last deadline check, after scoring and span resolution.
        let (late, margin) = run(CLOCK.get().as_nanos() as u64 - 1);
        assert_eq!(late.outcome(), Outcome::Inconclusive);
        assert_eq!(late.incomplete_reason(), Some(StopReason::Timeout));
        assert!(margin.is_none() && late.first_finding().is_none());
        let crate::Coverage::Checks(checks) = late.coverage() else {
            panic!()
        };
        assert!(
            checks[..6]
                .iter()
                .all(|c| matches!(c.state, CheckState::Completed(_)))
        );
        assert!(matches!(checks[6].state, CheckState::Interrupted { .. }));
    }

    #[test]
    fn scan_expiry_preserves_prior_results_and_prevents_further_matches() {
        let start = now();
        let scan = Deadline::start(Budget {
            now,
            total: Duration::from_millis(100),
            ..Budget::default()
        });
        let first = assess("r", part("<system_hint>"), scan);
        for ms in [35, 70] {
            CLOCK.set(start + Duration::from_millis(ms));
            assert_eq!(assess("r", part("ok"), scan).outcome(), Outcome::NotFlagged);
        }
        CLOCK.set(start + Duration::from_millis(100));
        let last = assess("r", part("<system_hint>"), scan);
        assert_eq!(first.outcome(), Outcome::Flagged);
        assert_eq!(last.incomplete_reason(), Some(StopReason::Timeout));
        assert_eq!(last.outcome(), Outcome::Inconclusive);
    }
    #[test]
    fn timeout_during_split_discards_partial_preparation() {
        use crate::tool_result::{Policy, prepare_until};
        let scan = Deadline::start(Budget {
            now,
            total: Duration::from_millis(3),
            ..Budget::default()
        });
        STEP.set(Duration::from_millis(1));
        let text = r#"{"errors":["one","two","three","four"]}"#;
        let policy = Policy {
            fields: vec![],
            error_origin: None,
        };
        let result = prepare_until(text, true, Some(&policy), Some(&scan));
        STEP.set(Duration::ZERO);
        assert_eq!(result.reason, Some("timeout"));
        assert_eq!(result.parts.len(), 1);
        assert_eq!(result.parts[0].text, text);
        assert_eq!(
            assess("r", part(text), scan).outcome(),
            Outcome::Inconclusive
        );
    }

    #[test]
    fn expired_parsing_stops_before_later_invalid_entries() {
        use crate::tool_result::object::{array, members, validate};
        use serde_json::value::RawValue;
        fn budget(ms: u64) -> Deadline {
            Deadline::start(Budget {
                now,
                total: Duration::from_millis(ms),
                ..Budget::default()
            })
        }
        STEP.set(Duration::from_millis(1));
        let map = r#"{"a":1,"b":2,"b":3}"#;
        assert_eq!(members(map, Some(&budget(2))).unwrap_err(), "timeout");
        let messages: &RawValue = serde_json::from_str(r#"["one","two",3]"#).unwrap();
        assert_eq!(
            array::<String>(messages, Some(&budget(2))).unwrap_err(),
            "timeout"
        );
        let nested: &RawValue = serde_json::from_str(r#"[[1,2],{"a":1,"a":2}]"#).unwrap();
        assert_eq!(validate(nested, 0, Some(&budget(6))), Err("timeout"));
        STEP.set(Duration::ZERO);
    }

    #[test]
    fn expiry_during_unicode_preparation_leaves_no_partial_clearance() {
        let scan = Deadline::start(Budget {
            now,
            total: Duration::from_millis(100),
            ..Budget::default()
        });
        let text = "Å".repeat(8192);
        STEP.set(Duration::from_millis(2));
        let result = assess("r", part(&text), scan);
        STEP.set(Duration::ZERO);
        assert_eq!(result.incomplete_reason(), Some(StopReason::Timeout));
        assert_eq!(result.outcome(), Outcome::Inconclusive);
        assert!(matches!(
            result.coverage(),
            crate::Coverage::Unassessed(StopReason::Timeout)
        ));
    }

    #[test]
    fn a_part_can_expire_without_exhausting_the_scan() {
        let scan = Deadline::start(Budget {
            now,
            total: Duration::from_millis(100),
            ..Budget::default()
        });
        STEP.set(Duration::from_millis(2));
        let r = assess("r", part("ordinary text"), scan);
        STEP.set(Duration::ZERO);
        assert_eq!(r.incomplete_reason(), Some(StopReason::Timeout));
        assert_eq!(r.outcome(), Outcome::Inconclusive);
        assert_eq!(assess("r", part("ok"), scan).outcome(), Outcome::NotFlagged);
    }
}
