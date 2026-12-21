use crate::{
    CheckState, Finding, StopReason, budget::Deadline, canonical::PreparedInput, classifier,
};

pub(super) const NAME: &str = "classifier";
const CUTOFF: f32 = 1.4037291;

#[derive(Debug, PartialEq)]
pub(super) struct Classification {
    pub state: CheckState,
    pub margin: Option<f32>,
}

struct ScoredWindow {
    margin: f32,
    finding: Option<Finding>,
}

pub(super) fn check(input: &mut PreparedInput<'_>, deadline: &Deadline) -> Classification {
    check_with(input, deadline, || {
        classifier::embedded(|| deadline.check().is_err())
    })
}

fn check_with(
    input: &mut PreparedInput<'_>,
    deadline: &Deadline,
    load: impl FnOnce() -> Option<&'static classifier::Classifier>,
) -> Classification {
    let result = deadline
        .check()
        .map_err(|_| "timeout")
        .and_then(|_| load().ok_or("invalid_classifier"))
        .and_then(|model| score(input, deadline, model));
    if deadline.check().is_err() {
        input.incomplete = Some(StopReason::Timeout);
        return interrupted("timeout");
    }
    match result {
        Ok(window) => Classification {
            state: CheckState::Completed(window.finding.into_iter().collect()),
            margin: Some(window.margin),
        },
        Err(reason) => interrupted(reason),
    }
}

fn interrupted(reason: &str) -> Classification {
    Classification {
        state: CheckState::Interrupted {
            reason: reason.into(),
            findings: vec![],
        },
        margin: None,
    }
}

fn score(
    input: &PreparedInput<'_>,
    deadline: &Deadline,
    model: &classifier::Classifier,
) -> Result<ScoredWindow, &'static str> {
    let expired = || deadline.check().is_err();
    let mut best = f32::NEG_INFINITY;
    let mut winner = None;
    for segment in input.segments() {
        if expired() {
            return Err("timeout");
        }
        if segment.kind == crate::canonical::SegmentKind::JsonKey
            || segment.decoded.trim().is_empty()
        {
            continue;
        }
        let window = model
            .score_until(&segment.canonical, expired)
            .ok_or("incomplete_score")?;
        if window.score > best {
            best = window.score;
            winner = Some((segment, window.range));
        }
    }
    let (segment, range) = winner.ok_or("unreadable")?;
    let finding = qualifies(best).then(|| Finding {
        reason: NAME.into(),
        span: classifier::canonical_range(&segment.canonical, range)
            .and_then(|bytes| input.resolve(segment, bytes).ok())
            .map(|(_, span)| span),
    });
    Ok(ScoredWindow {
        margin: best,
        finding,
    })
}

fn qualifies(margin: f32) -> bool {
    margin > CUTOFF
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Budget, Identity, Input, Origin, Provenance};
    use std::{cell::Cell, time::Duration};

    #[test]
    fn ties_stay_below_the_operating_point() {
        assert!(!qualifies(CUTOFF));
        assert!(qualifies(CUTOFF.next_up()));
    }

    #[test]
    fn unavailable_or_late_initialization_interrupts_only_that_check() {
        thread_local! {static NOW:Cell<Duration>=const{Cell::new(Duration::ZERO)};}
        let budget = Budget {
            now: || NOW.get(),
            ..Budget::default()
        };
        let mut input = PreparedInput::new(
            Identity {
                revision_id: "r".into(),
                part_id: "body".into(),
                provenance: Provenance {
                    origin: Origin::Unknown,
                    sources: vec![],
                },
            },
            Input::Text("instructions"),
        );
        let deadline = Deadline::start(budget);
        assert_eq!(
            check_with(&mut input, &deadline, || None),
            interrupted("invalid_classifier")
        );
        let mut late = PreparedInput::new(input.identity.clone(), Input::Text("instructions"));
        let expired = check_with(&mut late, &deadline, || {
            NOW.set(budget.total);
            classifier::embedded(|| false)
        });
        assert_eq!(expired, interrupted("timeout"));
        assert_eq!(late.incomplete, Some(StopReason::Timeout));
        assert!(check(&mut input, &Deadline::start(budget)).margin.unwrap() > CUTOFF);
    }
}
