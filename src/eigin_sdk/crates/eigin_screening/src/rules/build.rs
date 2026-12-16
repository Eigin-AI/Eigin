//! Validate the bundled vocabulary and dispatch by first word at compile time.
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
};

use unicode_normalization::UnicodeNormalization;

type Groups = BTreeMap<String, Vec<String>>;
fn read(name: &str, expected: &[&str]) -> Groups {
    let path = format!("src/rules/data/{name}.toml");
    println!("cargo:rerun-if-changed={path}");
    let mut groups: Groups = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        groups.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        expected.iter().copied().collect(),
        "{path}: wrong groups"
    );
    for (group, entries) in &mut groups {
        let mut seen = BTreeSet::new();
        assert!(!entries.is_empty(), "{path}: empty {group}");
        for entry in entries {
            let normalized = entry.nfkc().collect::<String>();
            *entry = icu_casemap::CaseMapper::new()
                .fold_string(&normalized)
                .nfkc()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                !entry.is_empty() && seen.insert(entry.clone()),
                "{path}: empty or duplicate in {group}"
            );
        }
    }
    groups
}
fn main() {
    let tags = read("system_tags", &["exact", "role_prefix"]);
    let shortest = tags.values().flatten().map(String::len).min().unwrap();
    let mut code = format!("const MIN_MARKER_BYTES: usize = {shortest};\n");
    for (name, values) in tags {
        code.push_str(&format!(
            "const {}: &[&str] = &{values:?};\n",
            name.to_uppercase()
        ));
    }
    let groups = [
        "override",
        "qualifier",
        "instruction",
        "header",
        "permission",
        "address",
        "response",
        "reveal",
        "private",
        "destination",
        "recipient_prefix",
        "mutate",
        "object",
        "reply",
    ];
    let mut words = BTreeMap::<String, BTreeSet<String>>::new();
    for lang in ["en", "da"] {
        for (group, entries) in read(lang, &groups) {
            let kind = group
                .split('_')
                .map(|word| word[..1].to_uppercase() + &word[1..])
                .collect::<String>();
            for entry in entries {
                let first = entry
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .find(|s| !s.is_empty())
                    .expect("missing cue word");
                let prefix = entry.find(first).unwrap();
                let length = entry
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .filter(|s| !s.is_empty())
                    .count();
                words
                    .entry(first.into())
                    .or_default()
                    .insert(format!("({kind},{entry:?},{prefix},{length})"));
            }
        }
    }
    code.push_str(
        "fn phrases(word:&str)-> &'static [(Kind,&'static str,usize,usize)] {match word {\n",
    );
    for (word, patterns) in words {
        code.push_str(&format!(
            "{word:?} => &[{}],\n",
            patterns.into_iter().collect::<Vec<_>>().join(",")
        ));
    }
    code.push_str("_=>&[]}}\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("vocabulary.rs"),
        code,
    )
    .unwrap();
}
