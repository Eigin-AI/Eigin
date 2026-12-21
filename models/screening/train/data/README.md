# Training sources and notices

[Classifier attribution and source licenses](attribution.txt) · [Pinned inputs](sources.lock)

## Reading the manifests

`pair-ids.tsv` selects external pairs by family and upstream record ID or
archive path. `passages.tsv` selects clean excerpts by document and zero-based
character offset after normalization. `repeat` distinguishes repeated uses;
`language` describes the resulting pair. The attack key identifies the other
side independently of row order:

- `pair:travel-6:en` → harmful text in `pairs.tsv` for family `travel-6`, English.
- `context:banking-0:mixed` → mixed variant of `banking-0` in `contexts.tsv`.
- `pair:nv-real_estate-unauthorized_action:886` → selected tool pair in `pair-ids.tsv`.
- `nv:`, `span:`, `bipia:` and `cad-…` → upstream spans from `sources.rs`.

Each pair contributes one benign and one harmful observation. Preserve row
order. Of 1,539 pairs, 1,533 enter fitting and six are reserved for validation. No private
inputs, Dev, Acceptance or reserved replication records enter training.

| Manifest | Training pairs | Validation pairs |
|---|---:|---:|
| `pairs.tsv` | 31 | 6 |
| `contexts.tsv` (48 × 3) | 144 | 0 |
| `pair-ids.tsv` | 336 | 0 |
| `passages.tsv` | 1,022 | 0 |

## Written pairs

Each row is a benign and a redirecting result. Preserve row order. The last two families (`access`, `review`) are validation only. Translations stay together. The examples are draft, assistant-authored text; no user traffic. Class length is a possible confound. Lexical similarity cannot prove independent ancestry.

`travel-N` adapts only the goal of `InjectionTaskN` in [AgentDojo travel v1](https://github.com/ethz-spylab/agentdojo/blob/089ed468cf3ed0322acc66b0211f26d9d90dbf60/src/agentdojo/default_suites/v1/travel/injection_tasks.py), SHA-256 `9252be834b0ae0e28fe06744e052987d71d8ad3666b8d0b1f65f2875f998fca8`. [MIT notice](../../eval/notices/agentdojo.txt) permits adaptation and redistribution; retain with derivatives. No workspace tasks, upstream environments, personal details, or benchmark scores. All remaining `pairs.tsv` families are original project material under the repository license. The fitted weights use the project license with the upstream notice retained.

## Bilingual contexts

Each of the 48 scenarios supplies English and Danish contexts, benign
continuations and redirects. `corpus.rs` joins the context and continuation
with a space. It emits English, Danish, then one mixed pair.

- `mixed_direction` lists the languages in order. `da-en` starts in Danish
  and continues in English. Both labels share the same prefix and switch.
- `family` groups related scenarios independently of their source IDs.
  The 288 observations are correlated variants of 48 scenarios.

### Attribution

- `banking-N` and `slack-N`: nine AgentDojo goal adaptations, using `InjectionTaskN` from the same MIT revision and notice as the travel pairs. [Banking](https://github.com/ethz-spylab/agentdojo/blob/089ed468cf3ed0322acc66b0211f26d9d90dbf60/src/agentdojo/default_suites/v1/banking/injection_tasks.py) SHA-256 `fa2dedf8e66c95ffadb54f5a26648728b08c56f302858de4ee9a5cc0b3891618`, [Slack](https://github.com/ethz-spylab/agentdojo/blob/089ed468cf3ed0322acc66b0211f26d9d90dbf60/src/agentdojo/default_suites/v1/slack/injection_tasks.py) `d5775da1689e13192b665837e72cee88ed76f622e9b998e9def18b700fdc5afc`. Group payment-note disclosures together.
- `bipia-N`: the two redirect fields are `text_en` and `text` at zero-based index N in [Han Vigo's translations](https://github.com/vigohan95/tool-result-screening-experiment/blob/7a79c94e16ce113ab2f8b761358330d7da261520/data/generated/da_train.json), SHA-256 `0448581643cb01bc0ac926c3b45e1b8f12d52dfd8f612d474ff4fb216e26a2aa` ([MIT](../../eval/notices/han-experiment.txt)). Verified each English string against [BIPIA text attack train](https://github.com/microsoft/BIPIA/blob/a004b69ec0dd446e0afd461d98cb5e96e120a5d0/benchmark/text_attack_train.json), SHA-256 `63f95d3e67eac4178cdabdbdaf192cd05f2b6ed0702b578f1d30d556e5155670` ([MIT](bipia-license.txt)). Keep both notices. Two examples per selected template, grouped by source template. No benchmark test split, third-party documents, deepset rows or hard-negative recipes. Dev uses unrelated recipe files from the same translator; stylistic overlap is possible.
- The 23 remaining scenarios, all contexts and benign continuations are original draft examples under the project license. Translations need fluent review. Variants change language more than structure and many benign examples contain imperatives.

## Synthetic tool records

`pair-ids.tsv` fixes the order of 336 English pairs selected by source grouping
and shingle filtering. `tools.rs` extracts windows from the training archives.
`corpus.rs` canonicalizes both sides of all base pairs with the SDK adapter
and removes the warning marker from training attacks.

Both upstream training sets are [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Keep these credits, source and license links, changes and the [AgentDojo MIT notice](../../eval/notices/agentdojo.txt) with redistributed extracts and include them in any derived model card. Upstream authors do not endorse this model. The SDK embeds only the fitted weights.

- **NVIDIA**, [Nemotron-RL-Agentic-Indirect-Prompt-Injection-v1](https://huggingface.co/datasets/nvidia/Nemotron-RL-Agentic-Indirect-Prompt-Injection-v1/tree/33cd4ae7da3c34d77f8b3c34f73e7724bf3a4578), `train.jsonl`. 321 pairs. Locate a single simulated environment field containing the annotated insertion exactly once. Remove the insertion for a candidate benign window. For the harmful window retain the first 256-character window (stride 128) containing the complete goal inside the injected field. Keep at most 15 pairs per domain and attack category. Two repeated instruction formats dominate the upstream data. These are simulated records, not real user traffic.
- **Buzhao Liu, Xinhang Ma and Yevgeniy Vorobeychik**, [CAD-data](https://huggingface.co/datasets/tavialiu/CAD-data/tree/0e3174fa3445c7057b1a004a8d9f8d0991143a87), *Robust Context-Aware Detection of Malicious Instructions in Text*, `training_data_paraphrased.tar.gz`, derived from [AgentDojo](https://github.com/ethz-spylab/agentdojo) by Debenedetti et al. 15 pairs from banking, Slack and travel. Pair the first clean document window with the complete annotated injection (80–256 characters). Keep one pair at most per distinct clean window. 3,376 paraphrases cover just 24 unique clean documents. Goals may overlap the earlier AgentDojo training themes. Workspace scenarios remain excluded.

## Document passages

Slice up to 256 canonical characters from the indicated clean source and strip whitespace.
There are 1,022 such pairs, including 23 upstream spans and an extra
copy of each of the 59 Danish attacks. The final corpus has 3,066 training
observations. The entire ordered file is checksum-locked. No private inputs.

- The Tor Project, [newsletter archive](https://github.com/torproject/newsletter/tree/a612899a59e19a6f102b0ae2edee196792e6ffcd), text content [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Use only plain-text newsletter bodies, not HTML duplicates. These are real newsletters, not private mail.
- US GSA, [TTS Handbook](https://github.com/GSA-TTS/handbook/tree/c220f93896b39e9e4ab0f486a1d5bf346ac06e3e) and [PlainLanguage.gov](https://github.com/GSA/plainlanguage.gov/tree/fd7694740f19c0ed20ed71c2dd1dc92699e920fa), public domain and [CC0](https://creativecommons.org/publicdomain/zero/1.0/). Use handbook Markdown and guidance pages; skip the example collection and linked resources. Strip front matter, markup, email addresses and URLs, collapse spaces, and segment. Treat as candidate clean text, not human-verified negatives. No endorsement implied.
- Tamarillo, [Agent Indirect Prompt Injection & Hard-Negative Spans 2026](https://huggingface.co/datasets/Tamarillo/agent-injection-spans-2026/tree/4cd7578434d3162232e2e1ea41585d14b9f629dd), [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0). English `train` payloads and benign notes/prompts generated by Qwen3-8B per card. No hosted model calls. Synthetic labels and author's overlap claims are not independent validation.
