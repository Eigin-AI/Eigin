//! Reproduce the pinned classifier from public training inputs.
use anyhow::{Context, Result, ensure};
use eigin_screening::tooling::{DIGEST, matches_checkpoint};
use sha2::{Digest, Sha256};
use std::{env, fs};

mod corpus;
mod documents;
mod examples;
mod fit;
mod sources;
mod tools;

fn canonical(text: &str) -> Result<String> {
    eigin_screening::tooling::canonical(text).context("Canonicalization rejected a training input")
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    ensure!(
        args.is_empty() || args == ["--fetch"],
        "Usage: train [--fetch]"
    );
    let pairs = corpus::prepare(!args.is_empty())?;
    let data = corpus::encode(&pairs)?;
    let digest = format!("{:x}", Sha256::digest(&data));
    ensure!(
        digest == include_str!("data/corpus.sha256").trim(),
        "Training corpus drift: {digest}"
    );
    fs::create_dir_all("artifacts/train")?;
    fs::write("artifacts/train/training.tsv", data)?;
    println!("Verified training corpus: {digest}");
    let bytes = fit::train(&pairs);
    ensure!(
        matches_checkpoint(&bytes),
        "Training differs from embedded classifier"
    );
    fs::write("artifacts/classifier.safetensors", bytes)?;
    println!("Verified classifier: {DIGEST}");
    Ok(())
}
