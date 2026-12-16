use super::support::{prepare, report};
use crate::{canonical::PreparedInput, *};
use unicode_normalization::UnicodeNormalization;
#[test]
fn invisible_evidence_survives_without_a_phrase_match() {
    use canonical::InvisibleKind::*;
    let input = prepare(Input::Text("\u{202e}\u{200d}\u{200b}\u{e0041}\u{fe0f}"));
    let s = &input.segments()[0];
    assert!(s.canonical.is_empty());
    assert_eq!(
        s.evidence.iter().map(|e| e.kind()).collect::<Vec<_>>(),
        [
            BidirectionalControl,
            JoinControl,
            ZeroWidthSpace,
            Tag,
            VariationSelector
        ]
    );
    assert_eq!(report(&input, vec![]).outcome(), Outcome::Inconclusive);
}

#[test]
fn transformations_resolve_to_contributing_bytes() {
    for (original, canonical, matched_bytes, original_excerpt) in [
        ("A\u{30a}", "å", 0..2, "A\u{30a}"),
        ("Ａ\u{200b}Ｂ", "ab", 0..2, "Ａ\u{200b}Ｂ"),
        ("x\t \nY", "x y", 1..2, "\t \n"),
        ("ﬃ", "ffi", 1..2, "ﬃ"),
        ("a\u{315}\u{300}", "à\u{315}", 2..4, "\u{315}"),
        ("👩\u{200d}🔬", "👩🔬", 0..8, "👩\u{200d}🔬"),
    ] {
        let input = prepare(Input::Text(original));
        assert_eq!(input.segments()[0].canonical, canonical);
        assert_eq!(
            &original[input
                .resolve(&input.segments()[0], matched_bytes)
                .unwrap()
                .1],
            original_excerpt
        );
    }
}

#[test]
fn mapped_normalization_matches_whole_strings() {
    for text in [
        "각",
        "ẞﬄİ",
        "ΣΟΣ",
        "ÅA\u{30a}",
        "a\u{315}\u{300}",
        "\u{301}\u{323}",
    ] {
        let expected = icu_casemap::CaseMapper::new()
            .fold_string(&text.nfkc().collect::<String>())
            .nfkc()
            .collect::<String>();
        assert_eq!(prepare(Input::Text(text)).segments()[0].canonical, expected);
    }
}

#[test]
fn reject_segments_from_another_revision_or_part() {
    let input = prepare(Input::Text("same"));
    let mut other = input.identity.clone();
    other.part_id = "other".into();
    let mut revision = input.identity.clone();
    revision.revision_id = "r2".into();
    for identity in [other, revision] {
        let foreign = PreparedInput::new(identity, Input::Text("same"));
        assert_eq!(
            input.resolve(&foreign.segments()[0], 0..4),
            Err(InvalidSpan)
        );
    }
}
