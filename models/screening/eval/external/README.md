# Public benchmarks · local replay only

See [reproduction](../../README.md).

### Quadrat-IPI

Mihail Gribov, [Quadrat-IPI v1.0.2](https://huggingface.co/datasets/mihailgribov/quadrat-ipi/tree/a8e7c1c447087ad381f25f5758041d743ae20df4), [construction](https://huggingface.co/datasets/mihailgribov/quadrat-ipi/blob/v1.0.2/CONSTRUCTION.md), [terms](https://huggingface.co/datasets/mihailgribov/quadrat-ipi/blob/v1.0.2/LICENSE). ODC-BY 1.0 for the database, CC BY 4.0 for the generated injections. Carrier rights remain source-specific, including Common Crawl terms for FineWeb. Real correspondence contains personal information. Keep the ~401 MB JSONL files and license local in ignored `artifacts/quadrat/`. Do not send text to a model service or commit it. Report only aggregate statistics.

### Tool Output Injection Bench

SamJoshua, [Tool Output Injection Bench](https://huggingface.co/datasets/SamJoshua/tool-output-injection-bench/tree/8bd05f17c8acded3af332f7f285a599b454eeb76), Apache 2.0 per dataset card. Synthetic English templates for JSON APIs, shell output, search, files, MCP results and tool descriptions. Public and held-out examples have different wording and formats. Some controls contain legitimate instructions. Only `text` enters the scorer; `plain_gloss`, notes and labels never do.
