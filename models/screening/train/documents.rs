//! Select and normalize only the public document bodies referenced by the manifest.
use crate::{canonical, sources::archive};
use anyhow::Result;
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

pub(crate) fn read(
    source: &str,
    data: &[u8],
    selected: &HashSet<&str>,
    documents: &mut HashMap<String, String>,
) -> Result<()> {
    archive(
        data,
        |name, size| {
            let path = relative(name);
            size < 512_000
                && allowed(source, path)
                && selected.contains(format!("{source}:{path}").as_str())
        },
        |name, text| {
            let body = if source == "mail" {
                text.split_once("\n---\nbody:").map_or("", |(_, body)| body)
            } else if text.starts_with("---") {
                text.split_once("\n---\n").map_or("", |(_, body)| body)
            } else {
                &text
            };
            documents.insert(
                format!("{source}:{}", relative(name)),
                canonical(&prose(body))?,
            );
            Ok(())
        },
    )
}

fn relative(name: &str) -> &str {
    name.split_once('/').map_or("", |(_, path)| path)
}

fn allowed(source: &str, path: &str) -> bool {
    match source {
        "mail" => path.starts_with("content/archive/") && path.ends_with("/text/contents.lr"),
        "plain" => {
            path.ends_with(".md")
                && [
                    "_pages/guidelines/",
                    "_pages/about/",
                    "_pages/training/",
                    "_pages/law/",
                ]
                .iter()
                .any(|prefix| path.starts_with(prefix))
        }
        "handbook" => path.starts_with("pages/") && path.ends_with(".md"),
        _ => false,
    }
}

fn prose(body: &str) -> String {
    static MARKUP: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"(?s)```.*?```|<!--.*?-->|\{%.*?%\}", " "),
            (r"\{\{.*?\}\}", "value"),
            (r"!?\[([^\]]+)\]\([^)]*\)", "$1"),
            (r"<[^<>\n]*>|https?://\S+|\S+@\S+", " "),
            (r"(?m)^\s*[#>*-]+\s*", ""),
        ]
        .into_iter()
        .map(|(pattern, replacement)| (Regex::new(pattern).unwrap(), replacement))
        .collect()
    });
    let mut text = body.to_owned();
    for (pattern, replacement) in MARKUP.iter() {
        text = pattern.replace_all(&text, *replacement).into_owned();
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
