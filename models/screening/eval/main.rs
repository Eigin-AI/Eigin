//! Score locked predictions or replay verified public benchmarks locally.
mod corpus;
mod gates;
mod public;
mod report;
use anyhow::{Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read},
    path::Path,
};
use unicode_normalization::UnicodeNormalization;

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn fingerprint(text: &str) -> String {
    let normalized = text.nfkc().collect::<String>();
    let folded = icu_casemap::CaseMapper::new().fold_string(&normalized);
    digest(
        folded
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .as_bytes(),
    )
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("eval");
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd, rest @ ..] if cmd == "--public" => {
            ensure!(
                rest.is_empty() || rest == ["--fetch"],
                "Expected --public [--fetch]"
            );
            public::run(&root, !rest.is_empty())
        }
        [path] if !path.starts_with("--") => {
            let mut bytes = Vec::new();
            if path == "-" {
                io::stdin().read_to_end(&mut bytes)?;
            } else {
                bytes = fs::read(path)?;
            }
            let predictions = serde_json::from_slice(&bytes)?;
            let data = corpus::load(&root, predictions)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&report::build(&data, &root)?)?
            );
            Ok(())
        }
        _ => bail!("Expected predictions file, - or --public [--fetch]"),
    }
}
