# Prompt screening

The SDK checks every completed tool result locally for system markers and commands aimed at the agent. Screening leaves permissions, approval prompts and model-visible text unchanged.

## What gets checked

The tool’s `screeningPolicy` declares each field’s format, origin and sources outside the result. All origins are screened: `External`, `System`, `User` and `Unknown`. Extra fields are unknown. A per-call error origin overrides the tool default. Missing or ambiguous declarations cause the full result to be assessed as one unknown part.

Plain text is the default. JSON keys and string values are checked separately. English and Danish cues can mix within one string. A quoted system marker such as `<system_hint>` can trigger a finding.

## Reading a result

- **Flagged:** `Assessment::first_finding()` gives the reason and original UTF-8 byte range, even on partial input.
- **NotFlagged:** all checks finished on the supplied part without a match. An excerpt covers only the text supplied.
- **Inconclusive:** coverage was incomplete and no finding was established.

The SDK allows 128 KiB and 4,096 JSON strings per part. The 100 ms result budget includes preparation and caps each part at 50 ms. Deadlines are cooperative. Diagnostics contain only fixed reasons and counts.

See the [Dev baseline](https://code.eigin.ai/dev/eigin/-/blob/main/tools/evals/screening/BASELINE.md) for rule coverage, misses and timings.
