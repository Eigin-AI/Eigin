use anyhow::{Context, Result};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

pub fn validate(sources_dir: &str, localized_swift: &str) -> Result<bool> {
    let generated = fs::read_to_string(localized_swift)
        .with_context(|| format!("reading {localized_swift}"))?;
    let valid_keys = extract_keys(&generated);

    let key_pattern = Regex::new(r#"String\(localized:\s*"([^"]+)"#).unwrap();
    let get_pattern = Regex::new(r"Localized\.get\(").unwrap();

    let mut errors: Vec<(String, usize, String)> = Vec::new();

    for entry in WalkDir::new(sources_dir).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if !is_source_file(path) {
            continue;
        }

        let content =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;

        errors.extend(
            unknown_keys(&content, &valid_keys, &get_pattern, &key_pattern)
                .map(|(line, key)| (path.to_string_lossy().to_string(), line, key)),
        );
    }

    if errors.is_empty() {
        println!("Validation passed. {} keys checked.", valid_keys.len());
        Ok(true)
    } else {
        eprintln!("Localization validation failed:");
        for (path, line, key) in &errors {
            eprintln!("{path}:{line}: unknown localization key '{key}'");
        }
        Ok(false)
    }
}

fn is_source_file(path: &Path) -> bool {
    let path_str = path.to_string_lossy();
    let excluded = ["/.build/", "/Pods/", "/DerivedData/", "/Tests/", "#Preview"];
    path.extension().and_then(|e| e.to_str()) == Some("swift")
        && !excluded.iter().any(|entry| path_str.contains(entry))
}

fn unknown_keys<'a>(
    content: &'a str,
    valid: &'a HashSet<String>,
    get: &'a Regex,
    key: &'a Regex,
) -> impl Iterator<Item = (usize, String)> + 'a {
    content
        .lines()
        .enumerate()
        .filter(move |(_, line)| !get.is_match(line))
        .flat_map(move |(line_idx, line)| {
            key.captures_iter(line)
                .map(move |cap| (line_idx + 1, cap[1].to_owned()))
        })
        .filter(move |(_, key)| !valid.contains(key))
}

fn extract_keys(content: &str) -> HashSet<String> {
    let pattern = Regex::new(r#"Localized\.get\("([^"]+)"#).unwrap();
    pattern
        .captures_iter(content)
        .map(|cap| cap[1].to_string())
        .collect()
}
