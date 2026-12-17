use super::super::{ConversationBlockKind::*, ConversationHeadingLevel::*};
use super::support::{expect, split};

#[test]
fn mixed_reply_preserves_boundaries_and_metadata() {
    let text = "# Title ##\nHello\nworld\n\n- list\n  ```swift\n  code\n  ```\n---\n| a |\n| b |\n$$\nx\n$$\n![a](b)";
    for streaming in [false, true] {
        expect(
            text,
            streaming,
            &[
                (Heading { level: H1 }, "Title"),
                (Paragraph, "Hello\nworld"),
                (List, "- list"),
                (Code, "code"),
                (Divider, ""),
                (Table, "| a |\n| b |"),
                (Math, "x"),
                (
                    Image {
                        src: "b".into(),
                        alt: Some("a".into()),
                        href: None,
                    },
                    "",
                ),
            ],
        );
        assert_eq!(split(text, streaming)[3].language.as_deref(), Some("swift"));
    }
}

#[test]
fn paragraph_breaks_keep_original_whitespace() {
    expect("", false, &[]);
    expect("\u{200b}# hi", false, &[(Paragraph, "\u{200b}# hi")]);
    expect(" \n\t", false, &[]);
    expect(
        "\n\ntext\n\nsoft\n\nend\n",
        false,
        &[(Paragraph, "\n\n\ntext"), (Paragraph, "soft\n\nend")],
    );
}

#[test]
fn headings_and_rules_interrupt_prose_and_lists() {
    for (marker, level) in [
        ("#", H1),
        ("##", H2),
        ("###", H3),
        ("####", H4),
        ("#####", H5),
        ("######", H6),
    ] {
        let title = format!("- a\n{marker} **bold** ###");
        expect(
            &title,
            false,
            &[(List, "- a"), (Heading { level }, "**bold**")],
        );
    }
    let prose = "#tag\n####### title";
    expect(
        &format!("{prose}\n---\n\n***\n___\n- a\n---"),
        false,
        &[
            (Paragraph, prose),
            (Divider, ""),
            (List, "- a"),
            (Divider, ""),
        ],
    );
}

#[test]
fn table_lookahead_and_first_non_row() {
    for middle in ["|---|---|", "| -- | -- |", "| :--- | ---: |", "| 1 | 2 |"] {
        let table = format!("| A | B |\n{middle}\n| a | b |");
        expect(
            &format!("before\n{table}\nafter"),
            false,
            &[(Paragraph, "before"), (Table, &table), (Paragraph, "after")],
        );
    }
    expect("| lone\ntext", false, &[(Paragraph, "| lone\ntext")]);
    expect("| a |\n---", false, &[(Table, "| a |"), (Divider, "")]);
}

#[test]
fn list_continuations_keep_indented_images_and_release_plain_lines() {
    let list = "1. a\n  ![alt](url)\n* b\n  wrapped";
    expect(
        &format!("intro\n{list}\nnext"),
        false,
        &[(Paragraph, "intro"), (List, list), (Paragraph, "next")],
    );
    expect(
        "- a\n![alt](url)",
        false,
        &[(List, "- a"), (Paragraph, "![alt](url)")],
    );
}

#[test]
fn ordinary_fences_and_math_show_partial_content() {
    for streaming in [false, true] {
        expect("$$\na $$ b", streaming, &[(Math, "a $$ b")]);
        expect(
            "$$\na $$ b\n$$\nx",
            streaming,
            &[(Math, "a $$ b"), (Paragraph, "x")],
        );
        expect("```swift\n![a](b)", streaming, &[(Code, "![a](b)")]);
        expect("```\n```", streaming, &[]);
    }
}

#[test]
fn all_markdown_line_endings_produce_the_same_display_text() {
    let reply = "## Title ##\nintro\nnext\n\n```swift\nfirst\nsecond\n```\n";
    for eol in ["\n", "\r\n", "\r"] {
        for streaming in [false, true] {
            expect(
                &reply.replace('\n', eol),
                streaming,
                &[
                    (Heading { level: H2 }, "Title"),
                    (Paragraph, "intro\nnext"),
                    (Code, "first\nsecond"),
                ],
            );
        }
    }
}

#[test]
fn combining_marks_inside_openers_keep_the_line_as_prose() {
    for text in [
        "## \u{301}hello",
        "![\u{301}](url)",
        "[![\u{301}](url)](dest)",
        "- \u{301}hello",
        "|\u{301}a\n|b",
    ] {
        for streaming in [false, true] {
            expect(text, streaming, &[(Paragraph, text)]);
        }
    }
}

#[test]
fn adjacent_blocks_preserve_rules_and_table_boundaries() {
    let table = "|---|---|\n| a | b |";
    let text = format!("---\nintro\n---\n***\n# Heading\n{table}");
    expect(
        &text,
        false,
        &[
            (Divider, ""),
            (Paragraph, "intro"),
            (Divider, ""),
            (Heading { level: H1 }, "Heading"),
            (Table, table),
        ],
    );
    let prose = "Some text\n|  |\nMore text";
    expect(prose, false, &[(Paragraph, prose)]);
}

#[test]
fn indented_fence_releases_the_next_list_item() {
    for gap in ["\n", "\n\n"] {
        let text = format!("1. Run:{gap}    ```bash\n    build\n    ```\n\n2. Check");
        expect(
            &text,
            false,
            &[(List, "1. Run:"), (Code, "build"), (List, "2. Check")],
        );
        assert_eq!(split(&text, false)[1].language.as_deref(), Some("bash"));
    }
}
