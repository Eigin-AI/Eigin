use super::super::{
    ConversationAttributionMarker, ConversationAttributionSource, ConversationBlockKind,
    ConversationBlockKind::*, conversation_attribution_markers,
};
use super::support::{expect, split};

const PAYLOAD: &str = r#"{"type":"attribution","source":"apple-weather"}"#;
const WEATHER: ConversationBlockKind = Eigin {
    source: ConversationAttributionSource::AppleWeather,
};

#[test]
fn attribution_waits_for_a_closed_fence_and_deduplicates_by_component() {
    let marker = format!("```eigin\n{PAYLOAD}\n```");
    for end in 1..marker.len() {
        expect(
            &format!("Rain\n{}", &marker[..end]),
            true,
            &[(Paragraph, "Rain")],
        );
    }
    let duplicate =
        "```eigin\n{\n \"source\": \"apple-weather\", \"type\": \"attribution\"\n}\n```";
    for streaming in [true, false] {
        expect(
            &format!("Rain\n{marker}\n{duplicate}\nnext"),
            streaming,
            &[(Paragraph, "Rain"), (WEATHER, PAYLOAD), (Paragraph, "next")],
        );
    }
    expect(&format!("```eigin\n{PAYLOAD}"), false, &[(Code, PAYLOAD)]);
    expect("```eigin", false, &[(Code, "```eigin")]);
    expect("```eigin\n```", false, &[(Code, "```eigin\n```")]);
}

#[test]
fn marker_lines_match_across_line_endings() {
    for eol in ["\n", "\r\n", "\r"] {
        let text = ["Rain", "", "```eigin", PAYLOAD, "```"].join(eol);
        let markers = conversation_attribution_markers(&text);
        assert_eq!(markers.len(), 1);
        assert_eq!((markers[0].start_line, markers[0].end_line), (2, 5));
        assert_eq!(split(&text, false)[1].kind, WEATHER);
    }
}

#[test]
fn unsupported_components_remain_code() {
    for payload in [
        "bad JSON",
        "\u{feff}{\"type\":\"attribution\",\"source\":\"apple-weather\"}",
        r#"{"type":"attribution","source":"apple-weather", }"#,
        r#"{"type":"attribution","source":"apple-weather","type":"unknown"}"#,
        r#"{"type":"attribution","source":"apple-weather","type":"\ud800"}"#,
        r#"{"type":"attribution","source":"apple-weather","source":{"nested":"\ud800"}}"#,
        r#"{"type":"unknown","source":"apple-weather"}"#,
        r#"{"type":"attribution","source":1}"#,
        r#"{"type":"attribution","source":"unknown"}"#,
        r#"{"type":"attribution","source":"apple-weather","url":"extra"}"#,
    ] {
        let text = format!("```eigin\n{payload}\n```");
        expect(&text, false, &[(Code, payload)]);
        assert_eq!(split(&text, false)[0].language.as_deref(), Some("eigin"));
        assert!(conversation_attribution_markers(&text).is_empty());
    }
    for lang in ["json", "eigin-ui", "Eigin"] {
        expect(
            &format!("```{lang}\n{PAYLOAD}\n```"),
            false,
            &[(Code, PAYLOAD)],
        );
    }
}

#[test]
fn markers_include_duplicates_but_skip_examples_and_open_fences() {
    let marker = format!("```eigin\n{PAYLOAD}\n```");
    let example = format!("````markdown\n{marker}\n````");
    expect(&example, false, &[(Code, &marker)]);
    let text = format!("☂️\n\n{marker}\n{example}\n{marker}\n```eigin\n{PAYLOAD}");
    let range = |start_line| ConversationAttributionMarker {
        source: ConversationAttributionSource::AppleWeather,
        start_line,
        end_line: start_line + 3,
    };
    assert_eq!(
        conversation_attribution_markers(&text),
        [range(2), range(10)]
    );
}
