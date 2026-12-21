//! Screening copies scoped to an immutable original part.
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Invisible metadata is reserved for structural analysis."
    )
)]

mod json;
mod normalize;

#[cfg(test)]
mod tests;
use crate::budget::Deadline;
use crate::{Identity, Input, InvalidSpan, StopReason};
use normalize::Map;
pub(crate) use normalize::segment;
use std::ops::Range;

/// Maximum UTF-8 bytes processed per part, before normalization.
pub const MAX_PART_BYTES: usize = 128 * 1024;
pub(crate) const MAX_JSON_STRINGS: usize = 4096;

/// A removed default-ignorable scalar and its location in both views.
pub struct Invisible {
    pub character: char,
    pub decoded_offset: usize,
    pub source: Range<usize>,
}

/// Distinguishes common formatting signals without assigning severity.
#[derive(Debug, PartialEq, Eq)]
pub enum InvisibleKind {
    BidirectionalControl,
    JoinControl,
    ZeroWidthSpace,
    Tag,
    VariationSelector,
    Other,
}

impl Invisible {
    /// Classify the original scalar independently of its surrounding text.
    pub fn kind(&self) -> InvisibleKind {
        use icu_properties::{
            CodePointSetData,
            props::{BidiControl, JoinControl, VariationSelector},
        };
        match self.character {
            '\u{200b}' => InvisibleKind::ZeroWidthSpace,
            '\u{e0001}' | '\u{e0020}'..='\u{e007f}' => InvisibleKind::Tag,
            c if CodePointSetData::new::<BidiControl>().contains(c) => {
                InvisibleKind::BidirectionalControl
            }
            c if CodePointSetData::new::<JoinControl>().contains(c) => InvisibleKind::JoinControl,
            c if CodePointSetData::new::<VariationSelector>().contains(c) => {
                InvisibleKind::VariationSelector
            }
            _ => InvisibleKind::Other,
        }
    }
}

/// How a segment participates in screening.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    Text,
    JsonKey,
    JsonValue,
}

/// One decoded string or plain text fallback, with a matching copy.
pub struct Segment {
    pub kind: SegmentKind,
    pub decoded: String,
    pub canonical: String,
    pub evidence: Vec<Invisible>,
    map: Map,
}

/// Original text and matching views for one revision and part.
pub struct PreparedInput<'a> {
    pub(crate) identity: Identity,
    pub(crate) original: &'a str,
    pub(crate) incomplete: Option<StopReason>,
    segments: Vec<Segment>,
}

impl<'a> PreparedInput<'a> {
    /// Prepare a single part without altering its original bytes.
    pub fn new(identity: Identity, input: Input<'a>) -> Self {
        Self::timed(identity, input, None)
    }
    pub(crate) fn timed(identity: Identity, input: Input<'a>, deadline: Option<&Deadline>) -> Self {
        if deadline.is_some_and(|d| d.check().is_err()) {
            return Self {
                identity,
                original: "",
                incomplete: Some(StopReason::Timeout),
                segments: vec![],
            };
        }
        let (original, reason) = match input {
            Input::Unsupported => ("", Some(StopReason::UnsupportedInput)),
            Input::Fallback(s) => (s, Some(StopReason::InvalidFormat)),
            Input::Text(s) | Input::Json(s) => (s, None),
        };
        let (segments, failure) = matching_views(
            original,
            matches!(input, Input::Json(_) | Input::Fallback(_)),
            deadline,
        );
        Self {
            identity,
            original,
            incomplete: reason.or(failure),
            segments,
        }
    }

    /// Matching views in source order.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Locate a nonempty canonical slice in the original part.
    pub fn resolve(
        &self,
        segment: &Segment,
        range: Range<usize>,
    ) -> Result<(&Identity, Range<usize>), InvalidSpan> {
        if !self
            .segments
            .iter()
            .any(|owned| std::ptr::eq(owned, segment))
        {
            return Err(InvalidSpan);
        }
        if range.is_empty() || segment.canonical.get(range.clone()).is_none() {
            return Err(InvalidSpan);
        }
        let source = segment.map.resolve(range).ok_or(InvalidSpan)?;
        self.original.get(source.clone()).ok_or(InvalidSpan)?;
        Ok((&self.identity, source))
    }
}

fn matching_views(
    text: &str,
    json: bool,
    deadline: Option<&Deadline>,
) -> (Vec<Segment>, Option<StopReason>) {
    if text.len() > deadline.map_or(MAX_PART_BYTES, |d| d.max_part_bytes) {
        return (vec![], Some(StopReason::InputLimit));
    }
    let plain = || segment(text, None, text.into(), deadline);
    if json {
        return match json::strings(text, deadline) {
            Ok(views) => views,
            Err(reason @ StopReason::InvalidFormat) => {
                (plain().into_iter().collect(), Some(reason))
            }
            Err(reason) => (vec![], Some(reason)),
        };
    }
    let Some(view) = plain() else {
        return (vec![], Some(StopReason::Timeout));
    };
    let unreadable = view.canonical.trim().is_empty();
    (vec![view], unreadable.then_some(StopReason::Unreadable))
}

pub(crate) fn readable_unit(text: &str) -> bool {
    text.len() <= MAX_PART_BYTES && !text.trim().is_empty()
}
