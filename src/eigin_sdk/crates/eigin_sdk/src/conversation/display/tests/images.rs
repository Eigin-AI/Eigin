use super::super::ConversationBlockKind::*;
use super::support::expect;

#[test]
fn image_candidates_resolve_on_completion_or_a_new_line() {
    for text in [
        "![alt](url",
        "![alt](url_(one)",
        "[![x](url)](link",
        "![x][ref]",
        "![a](b) extra",
    ] {
        expect(text, true, &[]);
        expect(text, false, &[(Paragraph, text)]);
        let continued = format!("{text}\nnext");
        expect(&continued, true, &[(Paragraph, &continued)]);
    }
    let linked = "[![alt](img_(one))](page_(two))";
    for end in 3..linked.len() {
        expect(&linked[..end], true, &[]);
    }
    expect(
        &format!("{linked}\n![](url)"),
        true,
        &[
            (
                Image {
                    src: "img_(one)".into(),
                    alt: Some("alt".into()),
                    href: Some("page_(two)".into()),
                },
                "",
            ),
            (
                Image {
                    src: "url".into(),
                    alt: None,
                    href: None,
                },
                "",
            ),
        ],
    );
}

#[test]
fn only_standalone_images_interrupt_prose() {
    let inline = "See ![alt](url) here.";
    expect(inline, false, &[(Paragraph, inline)]);
    let image = Image {
        src: "url_(one)".into(),
        alt: Some("alt".into()),
        href: None,
    };
    expect(
        "intro\n![alt](url_(one))\nend",
        false,
        &[(Paragraph, "intro"), (image, ""), (Paragraph, "end")],
    );
}

#[test]
fn streaming_image_keeps_preceding_prose_and_resolves_in_place() {
    let prefix = "intro\n\n![alt](url";
    expect(prefix, true, &[(Paragraph, "intro\n")]);
    expect(
        prefix,
        false,
        &[(Paragraph, "intro\n"), (Paragraph, "![alt](url")],
    );
    expect(
        &format!("{prefix})"),
        true,
        &[
            (Paragraph, "intro\n"),
            (
                Image {
                    src: "url".into(),
                    alt: Some("alt".into()),
                    href: None,
                },
                "",
            ),
        ],
    );
}

#[test]
fn partial_fence_prefix_keeps_an_unresolved_image_hidden() {
    let text = "intro\n![partial\n```e";
    expect(text, true, &[(Paragraph, "intro")]);
    expect(
        text,
        false,
        &[(Paragraph, "intro"), (Paragraph, "![partial")],
    );
}
