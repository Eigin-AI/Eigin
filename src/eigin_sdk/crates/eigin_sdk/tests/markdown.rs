use eigin_sdk::text::markdown::{html_to_markdown, truncate_markdown};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Deserialize)]
struct Example {
    name: String,
    html: String,
    base: Option<String>,
    expected: String,
}

#[test]
fn swift_examples() {
    for e in serde_json::from_str::<Vec<Example>>(include_str!("markdown/examples.json")).unwrap() {
        assert_eq!(
            html_to_markdown(e.html, e.base, None).markdown,
            e.expected,
            "{}",
            e.name
        )
    }
}

#[derive(Deserialize)]
struct Page {
    path: String,
    base: String,
}

#[test]
fn swift_page_and_corpus_outputs() {
    for page in serde_json::from_str::<Vec<Page>>(include_str!("markdown/pages.json")).unwrap() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/markdown")
            .join(page.path);
        let html = fs::read_to_string(&path).unwrap();
        let expected = fs::read_to_string(path.with_extension("markdown")).unwrap();
        let actual = html_to_markdown(html, Some(page.base), None).markdown;
        assert_eq!(actual, expected, "{}", path.display());
    }
}

#[test]
fn character_limits_and_warnings() {
    for (input, limit, expected, cut) in [
        ("", 0, "", false),
        ("abc", 0, "", true),
        ("one\r\ntwo three", 8, "one\r\ntwo", true),
        ("a👩🏽‍💻e\u{301}", 3, "a👩🏽‍💻e\u{301}", false),
        ("a👩🏽‍💻e\u{301}", 2, "a👩🏽‍💻", true),
        ("one two three", 9, "one two", true),
        ("one\ntwo three", 10, "one", true),
        ("one\n\ntwo\nthree four", 16, "one", true),
    ] {
        let out = truncate_markdown(input.into(), limit);
        assert_eq!(out.markdown, expected);
        assert_eq!(out.was_truncated, cut);
        assert_eq!(
            out.warnings,
            if cut {
                vec![format!("Content truncated to {limit} characters.")]
            } else {
                vec![]
            }
        )
    }
}

#[test]
fn deeply_wrapped_content_survives() {
    let html = format!(
        "{}<script>noise</script><p>Visible</p>{}",
        "<div>".repeat(1024),
        "</div>".repeat(1024)
    );
    assert_eq!(html_to_markdown(html, None, None).markdown, "Visible");
}

#[test]
fn navigation_label_breaks_and_host_aliases() {
    let html = r#"<nav><a href="https://www.example.org/docs">User<br>Guide</a><a href="/auth">Sign<br>in</a><a href="/login"><div>Sign</div>in</a><a href="https://www.www.example.org/x">Elsewhere</a></nav><p>Body</p>"#;
    assert_eq!(
        html_to_markdown(html.into(), Some("https://example.org".into()), None).markdown,
        "Site navigation: User Guide: https://www.example.org/docs\n\nBody"
    );
}

#[test]
fn code_span_break_keeps_words_separate() {
    assert_eq!(
        html_to_markdown("<p><kbd>Ctrl<br>C</kbd></p>".into(), None, None).markdown,
        "`Ctrl C`"
    );
}
