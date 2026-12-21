# Screening classifier

The classifier flags possible prompt injections in external or unknown tool
results after the deterministic rules find no match. It runs locally in the
[SDK](../../src/eigin_sdk/crates/eigin_screening/) and does not block content.

Run `just eval screening` from the repository root to check the full pipeline on Dev.

## Reproduce the weights

Run from `models/screening` (tested with Rust 1.97.1):

```sh
cargo run --locked --release --features train --bin train -- --fetch
```

Omit `--fetch` when cached. The trainer verifies all inputs, the ordered corpus
and a byte-for-byte match with the SDK asset. Outputs stay in `artifacts/`.
Keep Dev, Acceptance, private exports and reserved replication data out of training.

[Run evaluation](eval/README.md) · [Results and limitations](EXPERIMENTS.md) · [Training sources and licenses](train/data/README.md)
