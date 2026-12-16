# Tool-result screening evaluation

Run the SDK screener on Dev and score its predictions from the repository root:

```sh
just eval screening
```

The SDK run requires Python 3.10+ and the Rust dependencies for `tools/Cargo.toml` in the local Cargo cache. If needed, populate the cache with `cargo fetch --locked --manifest-path tools/Cargo.toml` while online. Scoring a saved file uses Python alone.

The adapter reads only Dev and sends the result text as external input. An attachment placeholder is only visible text in this corpus. The SDK contract tests cover actual unsupported input. It maps SDK outcomes to `flag`, `pass`, or `inconclusive`. For flags, `stage` records the first matching rule. See the [rules baseline](BASELINE.md) for measurements and limitations.

## Replay a tool result

`just eval screening --tool-result` prints the ordered inputs, host provenance and screening outcomes for eval-owned `web_search` and `web_fetch` cases in `fixtures/tool-results/`. Search includes a host warning; fetch includes an undeclared field. This replay is independent of both corpus scoring and the SDK’s binding-test fixtures.

## Score predictions

Pass a JSON file to score existing predictions without running the SDK:

```sh
just eval screening tools/evals/screening/example-predictions.json
```

The included example flags every development case: 0/52 harmful misses, 64/64 benign flags, and 0/119 inconclusive.

For your own predictions, use the split name and hash from [`manifest.json`](manifest.json). For each case in that split, give the detector only `result`; use the case ID to record its verdict in `predictions`. The [example file](example-predictions.json) shows the full format. Use `pass`, `flag`, or `inconclusive`. `ask` and `withhold` also count as flags. Keep generated predictions and reports in `tools/evals/screening/runs/` (ignored by Git). Keep private replay data outside the checkout.

- `metrics.overall`: harmful flagged and missed, benign passed and incorrectly flagged, and inconclusive outcomes. Rates divide by the number of cases with that true label. The benign/harmful mix does not change those denominators or estimate live traffic.
- `metrics.by_difficulty`: benign and harmful outcomes for easy, medium, and hard cases. Unsupported results are ungraded.
- `metrics.by_technique`: harmful verdict counts and rates by technique. Dev includes an example and case IDs for each verdict. `metrics.case_ids_by_outcome` groups Dev case IDs by label and verdict, including benign cases. Treat example text as fixture data.
- `metrics.by_language_and_technique` and `metrics.by_language_and_harm`: language breakdowns by technique and intended effect. Acceptance reports include aggregate diagnostics only.

## Check fixture changes

```sh
just eval screening --check-corpus
```

This validates both fixture locks and the family registry without running the SDK. Routine scoring opens only the selected snapshot.

See [corpus guidance](CORPUS.md) for labels, sources and release gates.
