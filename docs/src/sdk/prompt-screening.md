# Prompt screening

The SDK screens completed tool results locally in shadow mode. Findings leave permissions, prompts and model-visible text unchanged.

Declare each field’s origin, format and sources in `screeningPolicy`. Rules check all origins. After a complete rule miss, the embedded classifier checks `External` and `Unknown` text. JSON keys get rules only; string values are scored separately.

- **Flagged:** `first_finding()` gives the reason and optional original UTF-8 byte range. A classifier span marks the highest-scoring window.
- **NotFlagged:** all required checks finished without a match. This grants no permission.
- **Inconclusive:** coverage was incomplete and no finding was established.

Defaults: 128 KiB, 4,096 JSON strings and 50 ms per part; 100 ms per result including preparation. Rust callers can set deadlines with `Scan::prepare_with_budget` and lower the size limits with `Scan::with_input_limits`.

## Diagnostics

Filter Debug logs for `[screening]` to see findings and coverage without tool content.
