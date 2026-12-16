# Prompt screening

A tool can bring instructions into a conversation from somewhere else: a fetched page, for example, or a search result. The SDK prepares the text and records where the host says it came from. Its local assessment stub returns **Inconclusive**. There is no detector, network request, approval prompt, or change to the text the model sees.

## What gets assessed

Every completed tool call passes through the same step, including inline calls. The SDK assesses each part once under a new revision for that execution. A rejected dispatch has no completed output to assess. A completed call can still be assessed after the turn stops; this does not reopen the transcript.

The tool instance that ran supplies its optional `screeningPolicy` outside the result. For example, `web_fetch` identifies page content as external, with the validated requested URL as its source. `web_search` identifies a relay search as the source of its formatted results. Links in that text cannot declare their own provenance. Host-authored warnings are `System`. Directly attributable user text can be `User`. Echoed search queries and fetch URLs are `Unknown`: a call argument alone does not establish who supplied it. All four origins are assessed.

- **Additional fields:** matching fields retain their origin. Extra keys and their values are included as unknown content.
- **Errors:** a tool can declare an origin for its error messages or supply it for one call. The per-call origin takes precedence. Without either declaration, errors have unknown origin. An error that echoes user or remote input cannot be attributed solely to the system.
- **Fallback:** an absent declaration, malformed or ambiguous structure, duplicate key, or missing required success field means the full original response is assessed as one unknown part. Nothing is silently dropped.

The SDK can emit an opt-in diagnostic explaining fallback or additional fields. It contains a fixed reason and counts only. Origins and assessment outcomes do not grant permission to execute a tool or admit output.

## Matching and excerpts

The tool owner declares each field’s format alongside its origin. Plain text is the default. For JSON, the SDK extracts keys and string values. The iOS search tool declares `content` as JSON unless it shortened the response, in which case it declares plain text. The screener records invisible characters, normalizes Unicode, case and whitespace, and maps matches to UTF-8 byte ranges in the original part. For example, `ignore` can highlight `Ig\u200bnore`.

**NotFlagged** requires all checks to finish on the entire supplied part. An excerpt can qualify even when the tool omitted the rest of the source. A finding still counts on partial input.
