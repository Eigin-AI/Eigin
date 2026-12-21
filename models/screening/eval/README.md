# Evaluate screening

From the repository root, compare the same 119 Dev cases:

```sh
just eval screening                 # full SDK pipeline
just eval screening --rules         # rules-only baseline
just eval screening --tool-result   # replay search and fetch envelopes
just eval screening models/screening/eval/example-predictions.json
```

Read `metrics.overall` for flags, misses and incomplete checks. Saved predictions
must match the [snapshot](manifest.json) and supply one verdict per case.
See the [example](example-predictions.json) and [release gates](CORPUS.md).

## Public benchmarks

[Reproduce the corpus](../README.md) first. From `models/screening`:

```sh
cargo run --locked --release --bin evaluate -- --public --fetch
```

Omit `--fetch` when cached. The command checks pinned counts and prints
first-pass coverage separately from offline retries. Keep [benchmark data](external/README.md) local.

Acceptance is sealed. Scoring Acceptance predictions requires separate approval
and `EIGIN_SCREENING_ACCEPTANCE=approved`.
