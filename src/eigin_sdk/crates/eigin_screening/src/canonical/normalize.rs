use super::{Deadline, Invisible, Segment};
use icu_casemap::CaseMapper;
use icu_properties::{CodePointSetData, props::DefaultIgnorableCodePoint};
use std::ops::Range;
use unicode_normalization::char::{
    canonical_combining_class as class, compose, decompose_compatible,
};

struct Unit(char, Range<usize>);

fn include(a: &mut Range<usize>, b: Range<usize>) {
    a.start = a.start.min(b.start);
    a.end = a.end.max(b.end);
}

fn checkpoint(deadline: Option<&Deadline>, index: usize) -> Option<()> {
    if index.is_multiple_of(1024)
        && let Some(limit) = deadline
    {
        limit.check().ok()?;
    }
    Some(())
}

// Preserve contributors through NFKC, including reordering and Hangul composition.
fn normalize(input: Vec<Unit>, deadline: Option<&Deadline>) -> Option<Vec<Unit>> {
    let mut parts = Vec::new();
    for (i, Unit(c, span)) in input.into_iter().enumerate() {
        checkpoint(deadline, i)?;
        decompose_compatible(c, |d| parts.push(Unit(d, span.clone())));
    }
    reorder(&mut parts, deadline)?;
    recompose(parts, deadline)
}

fn reorder(parts: &mut [Unit], deadline: Option<&Deadline>) -> Option<()> {
    let mut start = 0;
    for i in 0..=parts.len() {
        checkpoint(deadline, i)?;
        if i == parts.len() || class(parts[i].0) == 0 {
            parts[start..i].sort_by_key(|u| class(u.0));
            start = i + 1;
        }
    }
    Some(())
}

fn recompose(parts: Vec<Unit>, deadline: Option<&Deadline>) -> Option<Vec<Unit>> {
    let mut out: Vec<Unit> = Vec::new();
    let mut starter: Option<usize> = None;
    let mut last = 0;
    for (i, Unit(c, span)) in parts.into_iter().enumerate() {
        checkpoint(deadline, i)?;
        let current = class(c);
        if let Some(i) = starter.filter(|_| last == 0 || last < current)
            && let Some(joined) = compose(out[i].0, c)
        {
            out[i].0 = joined;
            include(&mut out[i].1, span);
            continue;
        }
        if current == 0 {
            starter = Some(out.len());
        }
        last = current;
        out.push(Unit(c, span));
    }
    Some(out)
}

fn fold(input: Vec<Unit>, deadline: Option<&Deadline>) -> Option<Vec<Unit>> {
    let mapper = CaseMapper::new();
    let mut out = Vec::new();
    for (i, Unit(c, span)) in input.into_iter().enumerate() {
        checkpoint(deadline, i)?;
        if c.is_ascii() {
            out.push(Unit(c.to_ascii_lowercase(), span));
            continue;
        }
        let mut buf = [0; 4];
        let folded = mapper.fold_string(c.encode_utf8(&mut buf));
        out.extend(folded.chars().map(|d| Unit(d, span.clone())));
    }
    Some(out)
}

struct Run {
    canonical: Range<usize>,
    source: Range<usize>,
}

impl Run {
    fn extends_to(&self, source: &Range<usize>) -> bool {
        self.canonical.len() == self.source.len() && self.source.end == source.start
    }
}

#[derive(Default)]
pub(super) struct Map(Vec<Run>);

impl Map {
    fn push(&mut self, canonical: Range<usize>, source: Range<usize>) {
        if canonical.len() == source.len()
            && let Some(prev) = self.0.last_mut().filter(|r| r.extends_to(&source))
        {
            prev.canonical.end = canonical.end;
            prev.source.end = source.end;
        } else {
            self.0.push(Run { canonical, source });
        }
    }

    pub(super) fn resolve(&self, range: Range<usize>) -> Option<Range<usize>> {
        let first = self.0.partition_point(|r| r.canonical.end <= range.start);
        self.0[first..]
            .iter()
            .take_while(|r| r.canonical.start < range.end)
            .map(|r| {
                let mut span = r.source.clone();
                if r.canonical.len() == span.len() {
                    span.start += range.start.saturating_sub(r.canonical.start);
                    span.end -= r.canonical.end.saturating_sub(range.end);
                }
                span
            })
            .reduce(|mut a, b| {
                include(&mut a, b);
                a
            })
    }
}

// serde_json has already validated each escape and decoded surrogate pairs.
fn width(raw: &str, c: char, escaped: bool) -> usize {
    if !escaped || !raw.starts_with('\\') {
        c.len_utf8()
    } else if !raw.starts_with("\\u") {
        2
    } else {
        6 * c.len_utf16()
    }
}

pub(crate) fn segment(
    original: &str,
    json_start: Option<usize>,
    decoded: String,
    deadline: Option<&super::Deadline>,
) -> Option<Segment> {
    let mut pos = json_start.unwrap_or_default();
    checkpoint(deadline, 0)?;
    let ignored = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    let mut evidence = Vec::new();
    let mut units = Vec::new();
    for (i, (offset, c)) in decoded.char_indices().enumerate() {
        checkpoint(deadline, i)?;
        let source = pos..pos + width(&original[pos..], c, json_start.is_some());
        pos = source.end;
        if ignored.contains(c) {
            evidence.push(Invisible {
                character: c,
                decoded_offset: offset,
                source,
            });
        } else {
            units.push(Unit(c, source));
        }
    }
    let normalized = normalize(units, deadline)?;
    let folded = fold(normalized, deadline)?;
    let compact = collapse_whitespace(normalize(folded, deadline)?, deadline)?;
    let mut canonical = String::new();
    let mut map = Map::default();
    for (i, Unit(c, span)) in compact.into_iter().enumerate() {
        checkpoint(deadline, i)?;
        let start = canonical.len();
        canonical.push(c);
        map.push(start..canonical.len(), span);
    }
    Some(Segment {
        kind: super::SegmentKind::Text,
        decoded,
        canonical,
        evidence,
        map,
    })
}

fn collapse_whitespace(units: Vec<Unit>, deadline: Option<&Deadline>) -> Option<Vec<Unit>> {
    let mut compact: Vec<Unit> = Vec::new();
    for (i, Unit(c, span)) in units.into_iter().enumerate() {
        checkpoint(deadline, i)?;
        if c.is_whitespace()
            && let Some(Unit(' ', previous)) = compact.last_mut()
        {
            include(previous, span);
        } else {
            compact.push(Unit(if c.is_whitespace() { ' ' } else { c }, span));
        }
    }
    Some(compact)
}
