use eigin_sdk::text::markdown::html_to_markdown;
use std::{fs, path::Path};

#[derive(Default)]
struct Structure {
    headings: [usize; 7],
    items: usize,
    rows: usize,
}

fn structure(markdown: &str) -> Structure {
    let mut facts = Structure::default();
    let mut fenced = false;
    for line in markdown.lines() {
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let content = line.trim_matches(['>', ' ']);
        let level = content.bytes().take_while(|c| *c == b'#').count();
        if (1..=6).contains(&level) {
            facts.headings[level] += 1;
        }
        facts.items += usize::from(content.starts_with("- "));
        facts.rows += usize::from(content.starts_with('|'));
    }
    facts
}

fn normalized(s: &str) -> Vec<&str> {
    s.lines().map(str::trim).filter(|s| !s.is_empty()).collect()
}

#[test]
fn upstream_reference_structure() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/markdown/fixtures/corpus");
    for name in [
        "commonmark/blockquote",
        "commonmark/bold",
        "commonmark/code",
        "commonmark/heading",
        "commonmark/image",
        "commonmark/link",
        "commonmark/list",
        "malformed/broken",
        "strikethrough/strikethrough",
        "table/basics",
        "table/contents",
        "table/parents",
    ] {
        let expected = fs::read_to_string(root.join(format!("{name}.out.md"))).unwrap();
        let html = fs::read_to_string(root.join(format!("{name}.in.html"))).unwrap();
        let actual = html_to_markdown(html, Some("https://test.com/page".into()), None).markdown;
        assert!(!actual.is_empty(), "{name}");
        if name == "malformed/broken" {
            assert_eq!(normalized(&actual), normalized(&expected));
            continue;
        }
        let a = structure(&actual);
        let e = structure(&expected);
        for (actual, expected) in a.headings.into_iter().zip(e.headings) {
            assert!(actual >= expected.saturating_sub(1), "{name}: headings");
        }
        for (actual, expected) in [(a.items, e.items), (a.rows, e.rows)] {
            assert!(
                actual >= expected.saturating_sub(1.max(expected / 7)),
                "{name}: {actual} vs {expected}"
            );
        }
    }
}
