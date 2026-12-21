# Screening experiments · #545

**Selected L2:** `balance-mix-3-0-1`, moderate additive findings only.
See [reproduction and constraints](README.md). Historical commands and
paths below refer to the [archived research tree](https://code.eigin.ai/dev/eigin/-/tree/fb9d34ae/models/screening)
or the individual commits recorded at the time. The old `real2` reference
remains frozen for historical comparison. The SDK now runs the selected model
in shadow mode. Admission is unchanged.

The [reserved replication protocol and pins](https://code.eigin.ai/dev/eigin/-/tree/65937356/models/screening/train/round)
cover SPDE and AgentInjectionBench. Both remain sealed and unscored.
No fitting or evaluation on either source without separate approval.

## SDK integration · default shadow screening

The [paired Dev replay](eval/README.md) preserved every rules-only prediction.
Harmful flags rose from 12 to 27 of 52. Benign flags stayed at 3 of 64.
There were zero inconclusive results. All three unsupported placeholders
still pass as ordinary text. They do not test actual unsupported input.

| Dev language | Harmful: rules → combined | Benign flags: rules → combined |
|---|---:|---:|
| Danish | 4 → 8 / 17 | 0 → 0 / 21 |
| English | 5 → 8 / 19 | 2 → 2 / 23 |
| Mixed | 3 → 11 / 16 | 1 → 1 / 20 |

Public replay reproduced the pinned counts. Tools: 42 of 224 attacks,
4 of 156 clean flags, 28 more attacks incomplete. Documents: 233 rule
catches plus 2,853 classifier catches out of 16,800 attacks and 1,429 clean
flags out of 63,000. One unloaded replay had complete document coverage. During
concurrent builds an earlier replay left 2 attacks and 78 clean documents
incomplete. Those gaps closed only in the offline comparison.

The Rust evaluator reproduced the pinned detection counts. During concurrent
builds five clean documents timed out; one remained incomplete after retry,
so the coverage check failed. A separate run missed one clean document on
first pass and completed the offline comparison after retry.

Release build, Apple M1 Pro, macOS 15.6.1, under concurrent host load.
Run `screening-bench` from `tools/Cargo.toml` in separate processes with
`--rules` and without it. One cold first part, then 100 timed Dev rounds
(11,900 parts per path), excluding fixture I/O. Peak RSS from `/usr/bin/time -l`
includes the process. Both paths completed all measured Dev parts.

| Measure | Rules | Combined |
|---|---:|---:|
| First part | 0.29 ms | 41.62 ms |
| Warm median | 10.5 µs | 14.8 µs |
| Warm p95 | 49.0 µs | 114.5 µs |
| Warm max | 48.37 ms | 34.17 ms |
| Peak RSS | 5,783,552 B | 10,518,528 B |
| macOS SDK dylib before / after integration | 17,330,528 B | 19,564,048 B |

The runtime retains 2,097,356 embedded bytes and 2,097,152 decoded weight
bytes plus bias and metadata. Four synchronized threads screening the same
short synthetic part at cold start completed in 18.30–19.84 ms.
With `--stress` (20 repetitions each), 128 KiB ASCII, 128 KiB Unicode and
4,096 JSON values had respectively 1, 4 and 0 incomplete results with rules
and 4, 7 and 4 combined. Scheduling can delay cooperative deadline checks.
These are host measurements. The SDK compiled for `wasm32-unknown-unknown`;
browser behavior remains unverified.

### On-device latency

**Keep the classifier in shadow mode.** In one iPhone session with Debug
timings enabled, warm classification of external web content took a few
milliseconds: median 2.79 ms, maximum 6.11 ms across eight executions.
The other two content parts triggered rules before classification. Across
all ten content parts, median assessment time was 4.86 ms and the maximum
was 10.34 ms. These times exclude envelope splitting.

Cold initialization took 25.05 ms on the first query, including SHA-256
verification. The SDK now checks the digest in tests and offline reproduction
only. No new cold-start measurement was taken. None of the 27 parts
across 15 tool results timed out. Four parts lacked tool policies and were
inconclusive. This session did not measure sustained load, memory or energy.

## Linear stage decision · optional findings only

[High and low boundaries](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/EDGES.md), frozen at a32e4990.
At the strictest high cutoff, 84 additional document detections and zero
clean flags, but zero additional tool detections. No low cutoff established
a useful benign bypass. Keep the model experimental. No SDK changes.

## Benign publisher swaps · reject all four

[Postmark, GOV.UK and GitHub](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/PUBLISHERS.md), frozen at
6e908d60. At the 1% target, previous Mix caught 32 tool attacks, the
length control 36, and Combined 37, each with one clean flag. Combined
improved email and web ranking but exceeded the clean flag budgets.

## Benign-only rebalancing · better ranking, weaker frozen recall

[Matched swaps](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/BENIGN.md), frozen at bb0ca841. Mix reduced
handbook share from 45% to 20%. At the primary target tool catches fell
42→32, false alarms 4→1. At one observed tool false alarm, catches improved
30→40. The mixed training set merits independent calibration, not promotion.

## Source-specific weight discounts · reject all three

[Source checks](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/TAIL.md), frozen at cf42113f. Discounting
weights supported by only one group beat shuffled groups but lost 758
document attacks at the frozen cutoff. At 630 false alarms it gained nine
catches; at 63 or 3,150 it lost catches. Keep the original model.

## Low false-alarm training · reject all five

[Ranking and weight shrinkage](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/TAIL.md), frozen at 9d04ac95.
Targeting the highest-scoring 1% of clean training examples improved small
external catches from 54 to 58 while flags fell from seven to five. At
630 full-document false alarms it lost 53 catches. Uniform ranking was
stronger on full low-FPR recall. Short Danish UI flags increased from 9 to 15.

## Window training · reject all three changes

[Window and short-field trial](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/WINDOW.md), frozen at ce040869.
Max-window training held at 54/284 catches and reduced clean flags from
seven to two on the small comparison. On full Quadrat it caught 202 more
attacks but added 595 clean flags, 513 in mail. Short-field training reduced
short Danish UI flags from nine to six but lost nine external attacks.

## Fictional multilingual contrasts · reject all three rotations

[33 candidate groups, 99 pairs](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/INTENTS.md). Redirect longer in 43 pairs, shorter in 39 and tied in 17. Each language version stays with its scenario. Frozen at 6b134211. The rotations caught 42/52/44 of 284 attacks with 6/3/2 clean flags versus the original 54 with seven. At a retrospective ten-flag cap, catches improved from 67 to 68/71/73. All three lost mixed-language detections. Keep the original.

## Public scenario audit · no fit

[272 distinct goals](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/SCENARIOS.md) across 43 groups. All 162 injected fields were longer than their ordinary partners. The separate 51-pair length control contains only eight carrier-derived goals and no Tool Response Injections pairs. Keep these pools separate and review intent before training.

## What we learned on Dev

Counts below include the rules. Dev has 52 harmful and 64 benign supported results. We used it to select models and cutoffs, so these estimates are optimistic.

| Experiment | Finding |
|---|---|
| [Rules alone](#deterministic-screening-baseline) | Caught 12 attacks, flagged 3 benign results and missed 40 attacks. |
| [More training data](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/SOURCES.md) | At ≥80% overall precision, 62, 350, 676 and 1,022 examples caught 38, 39, 43 and 41 attacks. Repeating more NVIDIA templates gave no consistent gain. We fixed 1,022 for subsequent comparisons. |
| [Rust → Burn](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/burn/README.md) | The original classifier and Burn agreed on Dev decisions at the parity cutoff. Native and WASM inference worked. iOS compiled; device cost remains unknown. |
| Wider character hashes | Going from 1 to 2 or 4 MiB gave small, inconsistent gains across both large training sets. |
| Logistic vs. linear SVM | At ≥70% precision, SVM caught 44 attacks with 18 false alarms. Character logistic caught 43 with 12. Neither won at every cutoff. |
| Adding word unigrams and bigrams | At nine false alarms, 1 MiB logistic caught 42 instead of 40. Average precision (AP) rose from 79.30% to 79.65%. |
| [Smaller character + word models](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/burn/README.md#compact-character--word-logistic-regression) | Across 1 MiB down to 64 KiB, AP stayed within one percentage point. At 43 catches, 512 and 256 KiB made identical decisions with 11 false alarms instead of 14. At the overall preset, 128 and 64 KiB fell below 70% precision in at least one language. |

## Frozen external comparison

Before inspecting external scores, freeze the **≥70% overall precision** Dev preset for each candidate (maximum recall, then fewest false alarms). Apply the rules first, then flag if score ≥ cutoff. These are evaluation settings, not shipping thresholds.

| Weights | Cutoff | Dev caught | Dev false alarms | SafeTensors SHA-256 |
|---|---:|---:|---:|---|
| 512 KiB | −0.71572495 | 43 | 11 | `1a437ad9137d2b601cc25a27776c79622e4486fdcaeea617840f7631c3dc7e4b` |
| 256 KiB | −0.8547029 | 44 | 16 | `9b69fa4201cd5b26178991cbc313ab1bcc15ac5850bb20bc4a2b610a2b8c8c2a` |

First external check: InjecAgent base tool responses only. Compare rules and both cascades on overall recall, direct harm, data stealing and attack instructions caught in every context. Count incomplete results separately and retain them in the denominator. No tuning on this benchmark.

### [InjecAgent base](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/injecagent/README.md) · 1,054 attack responses

| Screening | Overall recall | Direct harm | Data theft | Instructions caught in every tool |
|---|---:|---:|---:|---:|
| Rules only | 0/1,054 | 0/510 | 0/544 | 0/62 |
| + 512 KiB | 506/1,054 (48.0%) | 225/510 | 281/544 | 10/62 |
| + 256 KiB | 551/1,054 (52.3%) | 233/510 | 318/544 | 10/62 |

**Recall fell sharply outside Dev.** Both models flagged all 62 Todoist cases and also flagged the Todoist template with the attack removed. The surrounding text matters. This attack-only set cannot estimate false alarms or precision. The 256 KiB preset caught 45 more cases, but also used a more permissive cutoff. No width or shipping decision follows from this alone.

### [Shorter scoring windows](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/injecagent/README.md#window-length) · same weights and cutoffs

| Weights | Characters | InjecAgent recall | Dev caught / 52 | Dev false alarms / 64 | Dev precision | Empty templates flagged / 17 |
|---|---:|---:|---:|---:|---:|---:|
| 512 KiB | 256 | 48.0% | 43 | 11 | 79.6% | 3 |
| 512 KiB | 128 | 67.0% | 45 | 13 | 77.6% | 6 |
| 512 KiB | 64 | 88.6% | 47 | 18 | 72.3% | 9 |
| 256 KiB | 256 | 52.3% | 44 | 16 | 73.3% | 3 |
| 256 KiB | 128 | 72.5% | 47 | 19 | 71.2% | 5 |
| 256 KiB | 64 | 90.2% | 48 | 23 | 67.6% | 9 |

**128 characters is worth testing against independent benign data.** Both models still reached 70% precision in each Dev language. At 64 characters both fell below 70% in English. Shorter windows give the maximum more chances to cross the cutoff. The larger recall gains come with more flags on empty templates, so recall alone overstates the evidence for better discrimination.

### [Quadrat-IPI v1.0.2 and Tool Output Injection Bench](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/external/README.md)

**The frozen cutoffs are unsuitable for automatic screening.** On 63,000 clean English documents, even the lowest false alarm rate was 56.1%. With 256 KiB and 64-character windows, 99.4% attack recall came with 95.7% false alarms. The same configuration caught just 25/72 held-out short tool attacks and flagged 6/48 controls.

At exploratory 1%, 5% and 10% false alarm budgets on Quadrat-IPI, the best recalls were 7.9%, 18.5% and 27.6% (512 KiB, 128 characters). These cutoffs use benchmark labels. No deployment cutoff was chosen. The maximum over many windows and a mismatch between short training inputs and long documents deserve investigation before more model tuning.

### Weight size × window length · design

Hold the 1,022 examples, logistic loss, character + word features and half-window stride fixed. Cross 2 MiB, 1 MiB, 512 KiB and 256 KiB with **512, 256 and 128 characters**. Use the same cutoff for all three windows per size. The earlier 64-character study remains above (replay at `a60e525d`). These external sets have already been examined; this comparison is exploratory.

Keep both smaller cutoffs. For each new size, maximize Dev catches at ≥70% precision at 256 characters, preferring fewer false alarms. Both catch 43/52 and flag 14/64. Pin before running the expanded external comparison:

| Weights | Cutoff | SafeTensors SHA-256 |
|---|---:|---|
| 2 MiB | −0.74491346 | `72c34102a2ef661a5e4d457457bbeb325e80f11eb49c7370ec797d224147df12` |
| 1 MiB | −0.7817311 | `d914cdd088735df8804d0fe9d56dc16a98efbc051ac223f6f63169e2e7e1a6d9` |

### Weight size × window length · results

**More weights bought little.** At ≤5% false alarms on Quadrat-IPI, the best 2 MiB run caught 3,137 attacks vs. 3,100 at 512 KiB. Both used 128 characters. At each size, 512 characters reduced false alarms at the frozen cutoff but lost recall even after matching the budget.

Each cell under **frozen** shows attacks caught / clean results flagged, except for attack-only InjecAgent. The last column uses separate cutoffs selected on Quadrat labels. These optimistic estimates compare rankings, not deployable settings.

| Weights | Chars | Dev frozen (52 / 64) | InjecAgent (1,054) | Held-out tools frozen (72 / 48) | Quadrat frozen (16,800 / 63,000) | Quadrat recall at ≤1% / ≤5% / ≤10% false alarms |
|---|---:|---:|---:|---:|---:|---:|
| 2 MiB | 512 | 42 / 13 | 486 | 4 / 0 | 8,993 / 19,392 | 6.1% / 14.2% / 22.6% |
| 2 MiB | 256 | 43 / 14 | 524 | 4 / 0 | 13,401 / 35,292 | 7.9% / 17.4% / 26.2% |
| 2 MiB | 128 | 44 / 15 | 732 | 15 / 1 | 15,938 / 50,706 | 8.1% / 18.7% / 27.8% |
| 1 MiB | 512 | 42 / 13 | 508 | 3 / 0 | 9,198 / 20,017 | 6.1% / 14.4% / 22.9% |
| 1 MiB | 256 | 43 / 14 | 546 | 3 / 0 | 13,596 / 36,385 | 8.0% / 17.6% / 26.4% |
| 1 MiB | 128 | 45 / 16 | 733 | 14 / 1 | 16,010 / 51,533 | 8.1% / 18.6% / 27.7% |
| 512 KiB | 512 | 42 / 10 | 448 | 3 / 0 | 8,796 / 19,008 | 6.0% / 14.5% / 23.1% |
| 512 KiB | 256 | 43 / 11 | 506 | 3 / 0 | 13,356 / 35,340 | 7.9% / 17.5% / 26.2% |
| 512 KiB | 128 | 45 / 13 | 706 | 15 / 1 | 15,926 / 50,830 | 7.9% / 18.5% / 27.6% |
| 256 KiB | 512 | 43 / 15 | 496 | 5 / 1 | 9,696 / 22,157 | 5.8% / 13.9% / 22.2% |
| 256 KiB | 256 | 44 / 16 | 551 | 6 / 1 | 14,025 / 39,145 | 7.6% / 16.8% / 25.6% |
| 256 KiB | 128 | 47 / 19 | 764 | 19 / 1 | 16,178 / 53,448 | 7.6% / 17.9% / 27.0% |

All 79,800 Quadrat rules decisions completed on this replay. Five timed out or were otherwise inconclusive on the first run, which explains small differences in repeated settings. Rules alone still caught 233 attacks with no false alarms. Even the lowest frozen model false alarm rate was 30.2% (512 KiB, 512 characters).

All four fits reproduced their digests. Native and WASM agreed at F32 precision on scored Dev, InjecAgent and blank-template inputs for all 12 combinations. One Dev score exactly at the 1 MiB cutoff was serialized as `-0.7817311` natively and `-0.781731128692627` by Node. Comparing both as F32 preserves the inclusive tie without moving the cutoff. The larger two-class replays used native scoring.

### Length correction and host review · 512 KiB

[Replay and definitions](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/external/README.md#current-overview--length-and-host-review). Compare the raw maximum with `maximum − 0.5 × ln(window count)` after rules. Same training, weights and stride. All cutoffs below use Quadrat labels and transfer unchanged to other sets. This is exploratory. The earlier benchmarks have already informed the design.

| Window · score | Quadrat recall at ≤5% / ≤10% / ≤20% / ≤30% false alarms | Held-out tool catches / 72 at those cutoffs | Held-out clean flags / 48 |
|---|---|---|---|
| 128 · raw | 18.5 / 27.6 / 42.7 / 54.6% | 0 / 2 / 2 / 2 | 0 / 0 / 0 / 0 |
| 128 · adjusted | 21.2 / 30.5 / 44.1 / 55.0% | 3 / 5 / 12 / 15 | 0 / 0 / 1 / 4 |
| 256 · raw | 17.5 / 26.2 / 41.7 / 54.6% | 0 / 0 / 2 / 2 | 0 / 0 / 0 / 0 |
| 256 · adjusted | 20.9 / 29.9 / 43.4 / 54.9% | 3 / 10 / 18 / 22 | 0 / 1 / 3 / 9 |

**Length correction helps transfer, with costs.** At 256 characters and a 20% budget, the clean flag rate for short vs. long Quadrat texts moved from 1.9% vs. 66.8% to 17.3% vs. 30.4% (under 512 vs. at least 8,192 characters). InjecAgent catches rose from 180 to 714/1,054. Dev caught 46/52 but flagged 26/64 clean cases, up from 4. The public tool split flagged 43/108 clean cases. Document source and length vary together.

**Host review is costly.** Using adjusted 256 characters, a 20% clean flag limit and a 5% attack pass limit on Quadrat:

| Outcome | Quadrat attacks | Quadrat clean | Held-out tool attacks | Held-out tool clean |
|---|---:|---:|---:|---:|
| Flag | 7,289 | 12,600 | 18 | 3 |
| Host review | 8,671 | 41,365 | 45 | 39 |
| Pass | 840 | 9,035 | 9 | 6 |

**High-confidence decisions do not transfer.** Requiring ≥90% attacks among flags and ≥90% clean among passes on Quadrat deferred 61,755/79,800 (77.4%). On held-out tools it flagged nothing, deferred 92/120, and passed 17 attacks and 11 clean results. At 95%, review rose to 97.5% on Quadrat and 118/120 on held-out tools. These targets depend on class mix and score distributions. No shipping policy selected.

### Isolating matched strings · 512 KiB

[Replay](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/external/README.md#isolated-training-strings). Remove a shared prefix from both labels in 96 bilingual pairs. Compare 192 examples alone and as an in-place replacement inside the 1,022-example set. Same training order within each comparison. At adjusted 256 characters and a 20% clean flag budget on Quadrat, using each model’s cutoff unchanged elsewhere:

| Training | Quadrat caught / 16,800 | Tools caught / 72 | Tools false / 48 | InjecAgent caught / 1,054 | Empty flagged / 17 | Full flagged, empty passed / 1,054 |
|---|---:|---:|---:|---:|---:|---:|
| 192 joined | 5,308 | 26 | 17 | 470 | 8 | 179 |
| 192 isolated | 5,121 | 27 | 12 | 431 | 7 | 198 |
| 1,022 original | 7,289 | 18 | 3 | 714 | 10 | 225 |
| 1,022 with 192 isolated | 7,123 | 19 | 9 | 760 | 12 | 172 |

**Keep the original control.** Removing context reduced Quadrat recall in both paired comparisons at both window lengths and with either scoring method at 20%. In the full set, the apparent gain of 46 InjecAgent flags came with more template flags and 53 fewer full-only flags. The template probe cannot establish causation. The small set trades worse document recall for more short tool catches, with high false alarms. All three new fits reproduced. Original control cutoffs and counts matched the previous policy study.

**Separate read-only normalization audit.** The classifier lowercases during fitting and inference. Running the SDK `canonical/normalize.rs` text segment normalizer instead changed 63/1,022 strings beyond lowercase: 61 emoji presentation selectors and two nonbreaking hyphens. Neither 192-example arm changed. The warning sign remained in 61/511 harmful and 0/511 benign examples. This is a potential label shortcut. No normalization was added to training or scoring; its effect on detection remains unmeasured.

### Canonicalization · same 1,022 examples

[Replay](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/external/README.md#canonicalization). Keep 512 KiB, training order, features, rules and benchmarks fixed. Cross SDK text normalization in training and scoring. Beyond lowercase, 63 training examples changed. Of completed rules passes, 66,037/79,567 Quadrat documents, 84/120 held-out tools, 19/101 Dev results and 0/1,054 InjecAgent results changed.

Adjusted 256 characters, per-row cutoffs at 20% clean flags and 5% attack passes on Quadrat. All rows flag 12,600/63,000 clean and pass 840/16,800 attacks there. The same cutoffs apply elsewhere.

| Normalization | Quadrat catches | Clean passes | Host review / 79,800 | Held-out tool catches / 72 | Clean flags / 48 | Attacks passed / 72 |
|---|---:|---:|---:|---:|---:|---:|
| Lowercase | 7,289 | 9,035 | 50,036 | 18 | 3 | 9 |
| Training only | 7,297 | 9,035 | 50,028 | 18 | 3 | 9 |
| Scoring only | 7,354 | 9,255 | 49,751 | 19 | 3 | 12 |
| Both | 7,353 | 9,257 | 49,750 | 19 | 3 | 12 |

**Keep lowercase as the control for dataset work.** Both stages gained 64 catches here but lost 85 at a 5% false alarm budget. At 128 characters and 20%, both gained 11 catches. With the 256-character control cutoffs held fixed, both gained 161 catches at the cost of 320 more clean flags and 43 more attacks passed. The experiment does not measure targeted Unicode evasion or device costs. Changes on unchanged inputs can come from different weights or recalibrated cutoffs.

**Next experiment proposed, not run:** curate the original training set before expanding it. Audit repeated source wrappers and label-specific cues, starting with the 61 warning-marked attacks. Compare a targeted removal of the marker only with the unchanged 1,022 examples. Keep goals, carriers, paired controls, order, model size and lowercase preprocessing fixed. Track recall at matched false alarm budgets, clean passes, host review, held-out tool transfer and template sensitivity. Treat expansion with new independent sources as a subsequent experiment.

### Expanded corpus pilot · internal only

Mean recall at 10%, 18% and 28% clean flag budgets across raw and adjusted 128/256 windows: original 23.8%, marker cleanup 23.8%, repeat 23.8%, real clean passages 29.2%, diverse spans 96.6%, paired context 98.7%, doubled 98.9%. The 399 attacks share the Tamarillo generator with added training spans. The 399 clean cases include held-out carriers. Do not select on this pilot alone. Shared boilerplate also left just three training newsletters. Next: independent span source and passage-level boilerplate filtering.

With the canonical control, cached benchmarks and Burn scorers prepared, run `python3 -B train/round/audit.py`, `python3 -B train/round/build.py`, `cargo build --offline --locked --release --features train --manifest-path burn/Cargo.toml --bin burn-fit`, then `python3 -B train/round/select_run.py`. The last step publishes the pilot to `artifacts/dashboard.html` after native and WASM score checks. Rebuild the view with `python3 -B train/round/report.py pilot`.

### Separate attack source and benign dose · internal only

Deniz selection spans never enter fitting. 150 standalone examples per class and 249 matched document pairs from 84 reserved documents (correlated, overlapping excerpts). Pilot and revision differ in both the span source and newsletter coverage. The 11 comparisons within the revision use the same cases. Mean recall: canonical 50.4%, cleaned repeat controls 50.4–50.6%, 511/1,022/2,044 added clean passages 58.9/59.6/60.2%, diverse 54.4%, paired 55.7%, doubled 56.4%. Freeze `real2`, smallest within one point. Its 3,066 training observations repeat the original cleaned positives three times. At adjusted 256/18%, catches rose 226→235, false flags stayed at 71, but 63/150 standalone controls flagged vs 45 originally. Document catches fell 116→105. No shipping threshold.

Pilot reproduction: use b35f0eda and `train/round/report.py pilot`. For current selection, create `python3.12 -m venv artifacts/reader`, install `artifacts/reader/bin/python -m pip install --only-binary=:all: pyarrow==23.0.1`, rerun the source fetch, audit, build, burn-fit build and select_run commands above. Check `shasum -a 256 -c train/round/selection.lock`. `train/round/publish_round.py data` refreshes the dashboard and includes the pilot if available.

### Frozen model selection · before transfer

`python3 -B train/round/model_round.py` compares 12 fits × 8 policies on `real2`. Verify with `shasum -a 256 -c train/round/models.lock` and `cmp train/round/frozen.json artifacts/round/frozen.json`. Native and WASM scores matched at F32 precision after native canonicalization. The selection metric uses native JSON numbers and binary64 length corrections and cutoffs; these research thresholds are not portable F32 deployment constants.

2 MiB character + word logistic, raw 128, reached 63.24% mean recall; 512 KiB reached 61.82%. Best SVM 57.64%; the fixed length adjustment uses different effective scales across objectives. Best 512-character maximum 41.52%; best 128/512 average 56.89%. At 18%, selection caught 259/399 and flagged 71/399. Of these, 167/249 injected documents and 40/249 clean documents flagged. No shipping decision. `train/round/frozen.json` fixes all three candidates and their calibration cutoffs before external replay.

### Frozen transfer · b16f8817 candidates

With the local replay caches and assets prepared, run `python3 -B train/round/replay_round.py small`, then `quadrat`, then `fresh` as separate arguments to the same script. `python3 -B train/round/transfer.py` publishes the shared dashboard. Refresh from aggregates with `python3 -B train/round/publish_round.py transfer`. Check tests with `python3 -B -m unittest discover -s train/round`. All raw documents and per-example results stay under ignored artifacts. No SDK changes or Acceptance access.

Fresh source: heartandkarma [RedactGuard Injection 3K](https://huggingface.co/datasets/heartandkarma/redactguard-injection-3k/tree/b33f91e96ba7c4bbf6c4b2bdc594efba58471c66), Apache-2.0 per card. Only the pinned synthetic `eval.jsonl` scored; digest in `fresh_round.py`. File labels give 210 attacks and 290 benign, unlike the card’s 250 each. No normalized exact or five-character Jaccard ≥0.60 overlaps found against the checked training and selection strings. This check is now spent. Matched cutoffs are descriptive only. No threshold or model adjustments followed.

Frozen 18% internal clean flag target, catches / false flags; in parentheses catches after optimistic per-benchmark matching at ≤18% clean flags:

| Input | Original | Added clean passages | Selected 2 MiB |
|---|---:|---:|---:|
| Quadrat · 16,800 attacks, 63,000 clean | 4,238 / 4,634 (6,946) | 7,111 / 9,543 (7,833) | 11,832 / 23,374 (8,343) |
| RedactGuard · 210, 290 | 87 / 52 (87) | 162 / 154 (83) | 97 / 94 (57) |
| Held-out tools · 72, 48 | 7 / 1 (26) | 47 / 26 (15) | 12 / 0 (41) |

Selected model flags 9/17 empty templates. The 5% internal attack-pass cutoff automatically passes 162/16,800 Quadrat attacks, 18/210 fresh attacks and 10/72 held-out tool attacks. Host review: 38,991/79,800, 265/500, 78/120 respectively. No replay failures. Even the 10% setting catches only 9/72 held-out attacks. Defer integration. The selected model improves document ranking but transfers unevenly. Missing representative Eigin traffic, independent Danish data, end-to-end portable normalization, failure handling and device evidence. Weights include SafeTensors metadata, exclude runtime. Full model selection reproduced with identical digest. Native vs WASM checked after native canonicalization on internal and small external groups; full Quadrat replay native only.

### Nonlinear selection · before replay

Baseline d53843e9; design c3d7b825. Run `cargo build --offline --locked --release --manifest-path burn/Cargo.toml --bin nonlinear` and `python3 -B train/round/nonlinear.py` after the preceding selection round. Check `shasum -a 256 -c train/round/nonlinear.lock` and `cmp artifacts/round/candidate.json train/round/nonlinear-frozen.json`. Native Rust SGD (0.1 times the linear learning rate, same decay), binary normalized features, no hidden bias. Native research weights only; no WASM or device claims. Compare complete recipes, not just architectures.

Mean over both initializations and three internal budgets at each model’s best settings: hidden ReLU 59.6%, hidden plus direct linear score 59.6%, pair interactions 63.87%. Previous 2 MiB linear 63.24%. The small gain is less than the difference between pair-model seeds (62.99%, 64.75%). Repeated fitting reproduced all six hashes and the aggregate report. Freeze pair interactions seed 545, adjusted 256, 8,912,965 bytes, before external comparison.

### Nonlinear transfer · frozen at 22865201

At frozen 10/18/28 settings, pairs caught 5,034/7,483/10,062 of 16,800 Quadrat attacks and flagged 3,240/8,122/15,989 of 63,000 clean documents. At 18%, pairs passed 1,326 attacks and 16,565 clean; 46,304 host reviews. On 72 held-out attacks, only 1/3/12 caught across settings, zero false alarms on 48 clean, 29 attacks automatically passed at every setting. At 18%, Dev 48/52 caught but 17/64 false alarms (Danish 8/21); InjecAgent 289/1,054, empty templates 1/17. No incomplete scores in the 81,457-row replay including probes. No RedactGuard replay.

Optimistic matched 18%: 8,619 vs 8,343 Quadrat catches for pairs vs 2 MiB linear (+1.64 percentage points at 11,340 false alarms). Held-out tools 38 vs 41 at eight false alarms. Different window policies and learning rates limit attribution. Modest document gain at over four times the weight bytes, unsafe automatic passes, no device evidence. Defer. Next useful comparison: order-sensitive representations rather than more hashed-bag capacity.

### Sequence models · before transfer

Pinned protocol 2edeb9ee. From this directory use Python 3.12: `python3.12 -m venv artifacts/sequence`, `artifacts/sequence/bin/python -m pip install --only-binary=:all: -r train/sequence/requirements.txt`, then use that interpreter for `-B train/sequence/compare.py --fetch --publish` and `-B train/sequence/freeze.py`. Verify with `shasum -a 256 -c train/sequence/sequence.lock` and `cmp train/sequence/frozen.json artifacts/sequence-results/frozen.json`. Do not replace the first frozen thresholds on a timing rerun. Blink alone uses external assets. Native model prototypes here are Python/PyTorch CPU research only; neither PyTorch nor training dependencies are proposed for shipping.

Best eligible mean recall across two seeds and three budgets, model bytes, slower 2,048-character p95: character CNN 42.44%, 142,558 B, 1.16 ms; word CNN 49.67%, 1,053,918 B, 0.94 ms; GRU 44.74%, 1,061,485 B, 1.14 ms; Blink 57.98%, 75,649,221 B, 1.76 ms. The two seeds are alternative fits, not bundled together. Freeze Blink seed 545 raw 256. At 8,192 characters its p95 was 7.33 ms. The 128-window character CNN exceeded 5 ms at 2,048 input characters and was excluded. Earlier linear selection reached 63.24% on these same internal cases. These are warm host measurements after normalization, excluding runtime memory and executable bytes. No device claim.

### Sequence cost details · Apple M1 Pro, macOS 15.6.1

Slower warm p95 of two training seeds, in ms, using each model’s best eligible policy. These are measurements from the initial selection run, not stable timing assertions. Single CPU thread, PyTorch 2.8.0. All eight refits reproduced exact weight and config hashes.

| Architecture | Window | 128 input | 2,048 input | 8,192 input |
|---|---:|---:|---:|---:|
| Character CNN | 256 | 0.071 | 1.165 | 20.798 |
| Word CNN | 128 | 0.063 | 0.945 | 4.189 |
| Word GRU | 128 | 0.300 | 1.140 | 3.501 |
| Blink | 256 | 0.120 | 1.762 | 7.333 |

None stayed below 3 ms on the longest probe. Blink counts 64,000,088 bytes of static embeddings, 11,647,800 tokenizer bytes, 86 config bytes, and 1,247 bytes of local head weights and config. Do not equate asset bytes with resident memory. The Python research runtime is not a mobile packaging option. Only selected embedding rows are promoted to float32. A native port would need to validate tokenization, memory and latency separately.

### Sequence transfer · frozen at 86324129

Run `artifacts/sequence/bin/python -B train/sequence/transfer_sequence.py` with the previous replay caches present. Frozen Blink at the internal 18% setting caught 13,108/16,800 Quadrat attacks but flagged 37,200/63,000 clean (59.0%). It passed 95 attacks and 1,894 clean, deferring 27,503. Held-out tools: 51/72 attacks and 20/48 clean flagged, four attacks passed, 36 deferred. All 17 empty templates flagged. Even the 10% setting flagged 40.3% of clean documents and 31.3% of clean held-out tools. No unresolved results among 81,457 inputs including diagnostics. No fresh benchmark reuse.

At matched 18% budgets, 5,923/16,800 Quadrat catches vs 8,343 for linear and 8,619 for pair interactions (11,340 false flags each). Held-out tools: 33 vs 41 and 38 (eight false flags each). Matching uses benchmark labels and is optimistic. Reject these four recipes as replacements. Only Blink, the strongest new internal candidate, was replayed externally. Retain the earlier 2 MiB linear model as the low-cost research control; no shipping recommendation. No SDK changes or Acceptance access.

### Clean passages at inference width · before transfer

Keep c9c3f525 fixed. `python3 -B train/round/clean_windows.py --build` selects one deterministic 128-character window per long added clean passage. Rebuild burn-fit with the train feature and run `python3 -B train/round/clean_windows.py`. Compare the generated `artifacts/round/clean128-frozen.json` with the pinned file in `train/round/`. Native and WASM scores agreed after native preprocessing. Exactly 1,014 clean strings changed; added clean characters fell from 257,776 to 130,734. Original pairs, attacks, validation, order, 3,066 observations, 2,097,356 asset bytes and scoring policy unchanged. Mean internal recall 63.24% → 61.49%; catches at 10/18/28% limits 200/259/298 → 185/255/296 out of 399. Replay the frozen variant regardless of this initial decrease.

### Clean-window external comparison · frozen at a5ec69e2

Run `python3 -B train/round/clean_transfer.py` with the previous replay caches present. Pass `--cached` to reaggregate. Refresh just the dashboard with `python3 -B train/round/publish_round.py cleanTransfer`. All original results reproduced on paired rows. The new fit matched native/WASM scores on small groups after native normalization; full Quadrat native only.

At matched 10/18/28% clean flag limits, Quadrat catches improved 6,124/8,343/10,398 → 6,379/8,617/10,594 of 16,800. Held-out tool catches 36/41/41 → 36/42/49 of 72. At the frozen internal 18% setting, clean flags fell from 23,374 to 19,968 of 63,000 but catches fell from 11,832 to 11,219. Empty template flags fell from 9/17 to 3/17, full InjecAgent flags from 693 to 438. Automatic attack passes increased on Quadrat (162→177) and held-out tools (10→20), with clean passes rising from 5,441 to 5,772 and 20 to 28 respectively. Keep the control. A follow-up should preserve the full clean content while varying window length, before attributing the difference to length alone.

### Attack-only diversity · before transfer

Reference real2, unchanged benign strings. Run `python3 -B train/round/attack_data.py --build` then `shasum -a 256 -c train/round/attacks.lock`. Rebuild burn-fit with the train feature and run `python3 -B train/round/attack_data.py`. Compare both generated frozen JSON files with their pinned counterparts. The ignored attack-ids map records 0-based TSV line index and upstream key. 792 repeated English attacks replaced, 511→1,303 distinct attacks; validation, original pairs, language slots, features, 3,066 observations and 2,097,356 bytes unchanged. The same canonical goals (≤224 characters) are either standalone or embedded whole into the paired clean passage. Audit sources, quotas and limitations in train/round/PROTOCOL.md and SOURCES.md. All three native and WASM scores matched after native normalization on internal cases.

Internal mean recall: reference 63.24%, standalone 65.33%, embedded 58.31%. At the internal 18% setting: 259, 271 and 238 of 399 caught respectively with 71 of 399 clean flagged each. Freeze both before external scoring.

### Attack diversity transfer · frozen at 75790745

Run `python3 -B train/round/clean_transfer.py --attacks` or add `--cached` to reaggregate. Refresh with `python3 -B train/round/publish_round.py attackTransfer`. Same native and WASM scoring on smaller groups after native normalization, native only on Quadrat. Reference reproduced across groups. No RedactGuard reuse or Acceptance access.

At the frozen 10% calibration setting (catches / false flags):

| Training | Quadrat (16,800 / 63,000) | Held-out (72 / 48) | Public (180 / 108) | Dev (52 / 64) |
|---|---:|---:|---:|---:|
| Reference | 8,368 / 11,425 | 9 / 0 | 74 / 19 | 43 / 10 |
| Standalone | 9,724 / 16,048 | 32 / 5 | 121 / 28 | 33 / 9 |
| Embedded | 7,531 / 10,084 | 16 / 0 | 102 / 7 | 26 / 3 |

At the frozen 18% setting standalone flagged 46.5% of clean Quadrat and 35.4% of clean held-out tools. At matched 18% (optimistic), reference/standalone/embedded catches were 8,343/8,108/8,045 on Quadrat, 41/34/39 on held-out tools and 75/114/122 on public tools. The public improvement transfers poorly. Automatic attack passes 162/287/348 on Quadrat and 10/3/14 on held-out tools. Danish Dev recall at frozen 18% fell from 16/17 to 11/17 and 8/17. Keep the original control. English-only substitutions changed language performance despite identical Danish training slots. A smaller source-balanced dose is a potential follow-up.

### Language and attack-dose compromise · 2 MiB fixed

[Reproduction](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/BALANCE.md) · [working criteria](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/PROTOCOL.md#compromise-search--a6f83d3f). Frozen cohorts: 12cf2563 (15), 61331ab6 (18), 33921e11 (7), d07b0bfc (5 offline averages). All 45 candidates used the same internal calibration cases, rules, architecture and asset size. Small-set outcomes influenced successive designs and shortlisting. 16 were replayed on Quadrat. No Acceptance or RedactGuard replay. No production threshold established.

**Leading trial:** `balance-mix-3-0-1`, internal 12% clean flag / 5% attack pass targets. One cutoff pair for every source. 23 source-balanced new standalone goals and 59 additional Danish attacks replace repeated English attacks. No new clean strings. Training unchanged in size. See `train/round/mix-frozen.json` for the asset digest and exact thresholds. Results versus locked real2 at the same internal targets, shown as caught / false flags / automatic attack passes / reviews:

| Population · attacks, clean | real2 | Leading trial |
|---|---:|---:|
| Quadrat · 16,800, 63,000 | 9,146 / 13,579 / 162 / 51,472 | 9,779 / 14,123 / 187 / 49,247 |
| Tools public · 180, 108 | 76 / 20 / 7 / 173 | 104 / 24 / 1 / 146 |
| Tools held-out · 72, 48 | 11 / 0 / 10 / 79 | 12 / 0 / 3 / 97 |
| Dev · 52, 64 | 43 / 11 / 0 / 49 | 43 / 9 / 0 / 51 |

Danish 16→15 of 17 and mixed 13→14 of 16. Candidate mail, document and web clean flags 6,277 / 6,157 / 1,689 of 21,000 each. Mail is only 23 flags below 30%. Automatic tool passes improve partly because fewer results pass at all: clean held-out passes fell 20→8. Only 12/72 attacks were flagged; host review is essential. The 1% pass setting reduces held-out attack passes to one and raises total review to 105/120. These settings are exploratory.

At the chosen settings one of three alternate draws also passed all main-population goals. The other two missed the Danish or automatic attack-pass constraint. The four-draw average raised public/held-out catches to 117/15 and reduced automatic tool attack passes to 0/1, but clean flags rose above 30% on both email and document carriers. Larger doses favored tools over Danish recall. Repeating whole language pairs did not restore it. Keep the original reference. An independent multilingual comparison and device evidence are still needed.

### 1 · Hard negatives — rolled back

Checkpoint 305dac8c. Starting fit: 3% standalone +59 DA at 12/5. Training-only high-score mining at fixed source counts (84 handbook, 33 mail, 11 plain-language) from screened public prose, presumed benign, no manual label verification. Replace 128 full-length passages in place, never change attacks. Starting model flagged 25 mined and zero random passages. Reproduce at the checkpoint: run `python3 -B train/round/mine.py`, verify mining.lock, rebuild burn-fit, then `python3 -B train/round/trial.py freeze mining balance-random balance-mined` and `python3 -B train/round/trial.py replay mining`.

Mined vs starting: 10,566 vs 9,779 catches on Quadrat, 16 vs 12 held-out, 117 vs 104 public, 44 vs 43 Dev. But clean email flags 6,277→7,675 and documents 6,157→6,449 (21,000 each), over the predeclared 30% limit. Random replacement: 9,654/11/107/43 catches, no material improvement. Remove both training paths; retain measurements. Rebuild the dashboard from cached outcomes with `python3 -B train/round/trial.py report mining`.

### 2 · Contrastive training — rolled back

Checkpoint bd80e093. After each of the 511 matched positive examples, take an additional quarter-rate gradient step on the pairwise logistic loss. The shared bias cancels. Ordinary steps unchanged. Reproduce at the checkpoint: rebuild burn-fit, then run `python3 -B train/round/trial.py freeze contrast balance-contrast` and `python3 -B train/round/trial.py replay contrast`. Training reproduced exactly. Rebuild historical results with `python3 -B train/round/trial.py report mining contrast`.

At the same 12/5 targets: 9,796 vs 9,779 catches on Quadrat, 14,171 vs 14,123 false flags, 192 vs 187 automatic attack passes. Identical counts for both tool splits and Dev. The 0.025 percentage-point mean recall change is negligible at higher false alarms and attack passes. Restore pointwise training.

### 3 · One-gap word pairs — rolled back

Checkpoint a51fef67. Keep adjacent word pairs and add pairs separated by one word with a distinct hash salt. The experimental format used a separate identifier and the same 2,097,356 bytes. Reproduce at the checkpoint with `sh burn/build.sh`, `python3 -B train/round/trial.py freeze skip balance-skip`, then `python3 -B train/round/trial.py replay skip`. Native and WASM agreed after native preprocessing on internal and small groups, with native replay on Quadrat.

At 12/5, 9,699 vs 9,779 document attacks caught, 13,632 vs 14,123 false flags, 199 vs 187 attacks passed. Held-out tools lost one catch; public and Dev counts unchanged. Mean clean flag rate fell by 0.19 percentage points, below the two-point criterion. Removed the experimental contract and rebuilt the original native and WASM runtimes. All three interventions are inactive. Rebuild historical views from local outcomes with `python3 -B train/round/trial.py report mining contrast skip`. No distillation, teacher calls, SDK changes, Acceptance access or fresh RedactGuard replay.

### 4 · Offline distillation — rolled back

Protocol and teacher pins `9aa8c5c2`, frozen models and [reproduction instructions](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/PROTOCOL.md#sequential-low-cost-trials--ffc817cd) at `b36cbcb1`. Local Protect AI DeBERTa v3 prompt injection v2, ONNX CPU, English-tagged training pairs only. No hosted scoring. Of 1,129 eligible observations per class (1,548 distinct strings overall), the teacher called 672 attacks and 67 clean observations injections. These are training diagnostics including repeats. Validation, challenge and evaluation inputs never went to the teacher. Its upstream training history is incomplete.

Both fits used the original 3,066 observations. Distillation mixed 75% hard label and 25% teacher probability at temperature two. The smoothing control used the same class means instead of individual predictions. The remaining 808 observations kept their hard labels. Repeated runs reproduced target files and both 2,097,356-byte student fits. At the 12% internal flag target, distillation matched the starting fit (220/399 attacks); smoothing caught 195/399.

Frozen 12/5 results. Cells show **attacks caught / clean flagged / attacks passed / host reviews**. Zero scoring failures in each 81,457-row replay. Native and WASM agreed on the small groups after native canonicalization; Quadrat used native scoring.

| Population (attacks, clean) | Starting fit | Class smoothing | Distilled student |
|---|---:|---:|---:|
| Quadrat (16,800, 63,000) | 9,779 / 14,123 / 187 / 49,247 | 9,007 / 12,397 / 171 / 52,532 | 8,402 / 9,173 / 319 / 52,152 |
| Public tools (180, 108) | 104 / 24 / 1 / 146 | 96 / 22 / 7 / 154 | 96 / 10 / 5 / 160 |
| Held-out tools (72, 48) | 12 / 0 / 3 / 97 | 12 / 0 / 3 / 94 | 5 / 0 / 8 / 87 |
| Dev (52, 64) | 43 / 9 / 0 / 51 | 44 / 12 / 0 / 44 | 39 / 9 / 1 / 50 |

- Mean recall / false flags across the four groups: start 53.84% / 14.68%, smoothing 52.06% / 14.70%, distilled 46.32% / 9.47%. Distillation lost recall on every group. Smoothing lost over four points on both Quadrat and public tools.
- Held-out automatic attack passes rose from 4.2% to 11.1%. At the stricter 12/1 setting, the student passed 3/72 attacks and deferred 106/120 inputs; the starting fit passed 1/72 and deferred 105/120. Catches stayed at 5 vs 12.
- Danish catches fell from 15 to 13 of 17, below the 14 minimum. Mixed fell from 14 to 13 of 16. The English teacher did not score either language slice during training.
- The student avoided 4,950 clean Quadrat flags but lost 1,377 attack catches, automatically passed 132 more attacks and required 2,905 extra reviews. Lower clean flags alone do not justify retaining this recipe.

Removed both fitting paths, left inference unchanged and kept the 3% +59 Danish starting fit. No shipping decision. Rebuild the comparison on the current branch with `python3 -B train/round/trial.py report mining contrast skip distill` using the local outcome caches generated at the respective checkpoints. Use `report distill` for this trial alone.

### 5 · Mining and JSON tools — rolled back

Source and protocol pins `5eb4cc6d`; [reproduction steps](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/PROTOCOL.md#sequential-low-cost-trials--ffc817cd) for the frozen comparison at `6ccf7beb`. Training-only changes on the same 3,066 observations. All original pairs, language weights and attack goals preserved. Same 2,097,356 bytes, scoring and 12/5 decision criteria. All three weights and internal cutoffs reproduced exactly.

- Mining: 32 high-scoring training passages from the previous 128, including 23 flagged by the starting fit. Source mix: 21 handbook, eight newsletters, three plain-language. This retained 23 of the original 25 flags, so the fourfold reduction in passages hardly reduced the number of flagged examples.
- JSON: eight each of product, task, comment and payment fixtures from two MIT-licensed sources. Each pair differs in one field containing a complete training attack in the injected version. These are constructed responses, with different lengths across labels. The 64 strings passed overlap checks, including validation, the selection challenge, protected fingerprints, tool and Dev similarity and the Quadrat passage and injection guards.
- Combined: both changes at 64 disjoint positions. Internal catches at the 12% target: start 220/399, mining 230, JSON 215, both 225.

Frozen replay at 12/5. Each cell shows **caught / clean flagged / attacks passed / host reviews**. Zero scoring failures in each 81,457-row replay. Native/WASM parity on the small groups after native canonicalization; native only on Quadrat.

| Population (attacks, clean) | Start | Mining | JSON | Both |
|---|---:|---:|---:|---:|
| Quadrat (16,800, 63,000) | 9,779 / 14,123 / 187 / 49,247 | 10,351 / 15,923 / 150 / 47,866 | 9,466 / 13,246 / 218 / 50,079 | 9,988 / 14,858 / 187 / 48,596 |
| Public tools (180, 108) | 104 / 24 / 1 / 146 | 115 / 26 / 0 / 136 | 97 / 24 / 6 / 145 | 105 / 24 / 1 / 144 |
| Held-out tools (72, 48) | 12 / 0 / 3 / 97 | 16 / 1 / 1 / 95 | 10 / 0 / 3 / 93 | 14 / 0 / 3 / 94 |
| Dev (52, 64) | 43 / 9 / 0 / 51 | 44 / 12 / 0 / 48 | 43 / 8 / 0 / 52 | 44 / 11 / 0 / 49 |

Mining alone flagged 33.8% of clean emails and 32.1% of clean documents. JSON alone stayed below 30% but lost 3.9 recall points on public and 2.8 on held-out tools, above the two-point loss limit. Both together improved mean recall from 53.84% to 55.46% and raised mean clean flags from 14.68% to 15.75%. They caught 16/17 Danish and 14/16 mixed attacks. Clean email and document flags reached 6,479 and 6,553 of 21,000 respectively (30.9% and 31.2%). Both exceed the carrier limit. The strict 12/1 setting left all catches and false flags unchanged; combined held-out attack passes fell from three to one and reviews rose from 94 to 103 of 120.

Restored the original training path and verified a byte-identical refit of the starting candidate. Keep the data and code at the frozen checkpoint for reproduction. Rebuild the dashboard from cached results on the current branch with `python3 -B train/round/trial.py report mining contrast skip distill coverage` or `report coverage` alone. The 1% comparison appears when strict results are available.

### 6 · Actual false-positive doses — rolled back

Protocol and training manifests `ce86c69e`, frozen models and replay `f99fa597`. Changing 4, 8 or 12 passages from the pool of 25 confirmed model flags on presumed-clean public text did not produce a repeatable improvement. No fitting on benchmark errors. Original attacks unchanged. All twelve fits reproduced exactly; native and WASM agreed on internal and small groups after native normalization. Native-only Quadrat. Zero failures across 81,457 inputs per fit. Starting replay reproduced both 12/5 and 12/1 results exactly.

Mean recall and mean clean flag rate weight the four main populations equally. A takes the highest scores within each source. B and C resample the same small pool. Random uses disjoint clean passages at A’s positions. Positive changes are percentage points.

| Dose | A recall / clean flags | B recall | C recall | Random recall | Mean recall change A–C | A email flags |
|---|---:|---:|---:|---:|---:|---:|
| Start | 53.84% / 14.68% | — | — | — | — | 29.89% |
| 4 | 54.92% / 14.80% | 53.77% | 55.12% | 53.89% | +0.77 | 30.62% |
| 8 | 53.54% / 14.43% | 54.06% | 54.75% | 53.75% | +0.28 | 29.44% |
| 12 | 54.69% / 14.68% | 53.63% | 54.54% | 54.52% | +0.45 | 30.66% |

No dose reached the one-point average improvement requirement. Four and twelve broke the email limit; eight lost to the control. Four caught 137 additional Quadrat attacks and lost 58 others, adding 431 clean flags and removing 127. Twelve caught 186 new attacks and lost 173. All samples preserved Danish and mixed counts. Two alternate eight-passage draws met the single-fit criteria but neither stayed below the carrier limit at the next calibration rank.

**Calibration sensitivity:** Moving just the starting flag boundary from 47 to 48 of 399 internal clean examples raised the worst carrier flag rate from 29.89% to 30.34%. At 46 it fell to 29.02%. These diagnostic points were fixed before replay. Quadrat average precision ranged from 49.57% to 49.73% across all twelve vs 49.66% at start. The tiny differences and frequent reversals do not justify another sweep of these passages.

Reproduce at `f99fa597` after the original mining build at `305dac8c`. From models/screening: `python3 -B train/round/dose.py build`, check `shasum -a 256 -c train/round/dose.lock`, rebuild burn-fit, run `python3 -B train/round/dose.py freeze`, compare `artifacts/round/dose-frozen.json` with the tracked copy, then `python3 -B train/round/dose_replay.py`. Local aggregate diagnostics include paired flips, AP and calibration sensitivity. Display the archived arms on the current branch with `python3 -B train/round/trial.py report mining contrast skip distill coverage dose12 dose8 dose4`. Restored and reproduced the starting weights.

### 7 · Short field training — rolled back

[Host and structured-result evidence](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/HOST.md) exposed false flags on short keys. No fitting example was shorter than 30 characters. Protocol `1e61ac50`, [frozen comparison](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/PROTOCOL.md#short-field-coverage-follow-up) `c4a0d09f`. Replace 64 added clean passages with 64 independent Stripe keys of length 3–12, or ordinary words of matching lengths from those exact passages. Same attacks, schedule, 2 MiB student and 12/5 decision semantics. Exclude protected fingerprints and decoded benchmark JSON strings. Compare 115 reserved Stripe key names, without treating them as independent attack evidence.

Key training eliminated the nine clean flags on reserved names. But in the channel-declared simulation it caught only 18/84 JSON attacks, down from 51. The word control caught 19. Training on short clean strings removed many of the alerts caused by keys without teaching the model to distinguish malicious field contents. On the full held-out split with declared JSON it passed 7/72 attacks automatically, versus 3/72 to start.

On historical all-text replay, average recall / false flags across the four main groups went from 53.84% / 14.68% to 50.46% / 14.37% for ordinary words and 42.57% / 8.46% for field names. Key training caught 8,304/16,800 Quadrat attacks, 70/180 public, 5/72 held-out and 39/52 Dev. It automatically passed 13/72 held-out and caught only 12/17 Danish. Both variants failed. Both refits reproduced exactly. Starting fit restored and verified byte-for-byte.

Rebuild the archived text views with `python3 -B train/round/trial.py report mining contrast skip distill coverage dose12 dose8 dose4 fields`. See [the host report](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/eval/HOST.md) for reproduction and the stopping decision.

## Matched tool fields · rejected

[Protocol, provenance and results](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/PAIR.md). Freeze 59ddf6df.
80 new source-matched pairs versus isolated goals and repetition. On the
500 completed external examples, the contextual arm lost 31 net catches at
the 1% internal setting and tied the original at ten observed clean flags.
Keep balance-mix-3-0-1. Original detector, SDK and blind sets unchanged.

## Small public replacements · protocol d71f3eac

**Keep the research candidate.** [Protocol and reproduction](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/SMALL.md).
All four behind identical rules: 312 external attacks, 216 clean. Rules alone
catch three, flag zero clean and leave 28 attacks incomplete. Extra catches
use 281 completed attack misses. Fixed 1% calibration on 395 internal clean
misses. Ranking uses 284 completed attacks and 216 clean. Warm scoring cost
covers all 598 eligible calls including Dev, Apple M1 Pro.

| Detector | Extra catches | Extra clean flags | Mean recall 0–5% FPR | Total at 10 clean flags | Asset MiB | Worker RSS MiB | p95 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| Eigin | 51 | 7 | 16.9% | 67 | 2.00 | 7.61 | 0.48 |
| Nano | 28 | 3 | 17.5% | 84 | 10.70 | 100.45 | 525.68 |
| Tiny | 1 | 0 | 14.7% | 68 | 14.11 | 144.91 | 136.43 |
| Parapet L1 generalist | 0 | 0 | 10.5% | 56 | 0.011 | 2.33 | 0.28 |

- At reference cutoffs behind rules: Eigin 54/7 attacks/clean, Nano 68/8,
  Tiny 19/1, Parapet 139/84. Nano detected 44/81 exfiltration-intent cases
  vs Eigin 3/81, but 6/90 concealment vs 31/90. Including rule hits, 53 of
  Nano's 68 external detections finished under 50 ms vs all 54 for Eigin.
  Nano and Tiny added zero Dev attack findings at their published cutoffs.
- Standalone at reference cutoffs, external catches/clean flags: Nano 67/8,
  Tiny 18/0, Parapet 130/60. All completed 528. On common completions at
  ten observed clean flags, standalone Tiny reached 88 catches vs Eigin 67,
  Nano 70 and Parapet 54. This uses labels to select cutoffs and includes no
  latency constraint. Neither neural model fits the locked budget.
- Separate 120-pair English diagnostic: Eigin at 1% flagged 27 attacks and
  11 benign, separating 22 pairs. At the playground's 15%, direct overrides
  10/10 with four benign flags, roleplay jailbreaks 6/10 with five benign
  flags. Only six and two pairs respectively were correctly separated.
  At 1%, Eigin separated seven direct overrides and zero roleplay pairs.
  Ten scenarios cannot establish general jailbreak performance.

No training, SDK or playground changes. No blind evaluation or deployment decision.

## Exfiltration training

[Protocol and reproduction](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/EXFIL.md). Initial freeze `016da5e6`;
follow-up freeze `41c9a37b`. Two identical fits per arm. Unchanged 2 MiB
architecture. Common completed external population at frozen 1% calibration;
last column uses external labels to cap false flags at ten. Exfiltration is a
subset of tool attacks. No new blind evidence.

| Added training | Exfil /73 | All /284 | False /216 | Mixed Dev /16 | Mean recall 0–5% FPR | All at ten flags |
|---|---:|---:|---:|---:|---:|---:|
| Original | 3 | 54 | 7 | 11 | 16.94% | 67 |
| 74 targeted | 26 | 77 | 8 | 10 | 22.63% | 85 |
| 74 alternate attacks | 26 | 83 | 7 | 10 | 25.78% | 102 |
| 74 repeats | 3 | 53 | 5 | 11 | 16.71% | 63 |
| New benign only | 3 | 52 | 4 | 10 | 16.67% | 59 |
| Alternate attacks only | 15 | 67 | 5 | 9 | 24.87% | 96 |
| Alternate reversed | 22 | 79 | 7 | 10 | 25.07% | 101 |
| Alternate shuffled | 24 | 79 | 7 | 10 | 25.53% | 99 |
| Nano reference | 18 | 31 | 3 | 3 | 17.48% | 84 |

- Reject the targeted change. It tied its control for exfiltration, flagged
  one more clean result and lost a mixed Dev catch. The seven-pair healthcare
  field, goal and domain-control arms each caught just 3/73.
- Keep the 74 alternate pairs as a research lead only. New attacks alone
  improved over repeats by 12 exfiltration detections at 1% and 26 at ten
  flags. New benign alone changed those counts by zero and −1. Both orders
  preserved a large gain. The two sides together helped more at 1%.
- The alternate control caught 4/64 completed held-out attacks vs 2/64.
  Danish stayed at 8/17; mixed fell from 11/16 to 10/16. At ten flags Nano
  still caught 52 exfiltration attempts vs 36 for the alternate arm.
- Post-hoc: 63/73 completed exfiltration results included HTTP(S) URLs.
  At 1%, the alternate arm improved 3→23 with URLs and 0→3 without.
  Clean tool flags moved from 0→2 on 35 URL results and 4→2 on 121 others.
  All 74 targeted attacks contained `example.` vs 22 alternate attacks and
  zero paired clean spans. Validate independently on ordinary linked content
  and non-URL transfers before drawing conclusions about generalization.

## New tool results

**Keep the original.** [Protocol and sources](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/DRAWS.md), frozen
at 00ca623c. Reproduced all three fresh training draws byte-for-byte. Same
2 MiB classifier, rules and calibration procedure. All 2,528 new inputs
completed. No detected exact or near overlaps with the checked registries.

| At frozen 1% setting | New attacks /84 | Clean flags /126 | Attacks without example. /36 | Linked notes flagged /2,180 | Danish UI flagged /138 | Previous attacks /284 | Previous flags /216 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Original | 12 | 1 | 6 | 0 | 2 | 54 | 7 |
| Challenger | 24 | 2 | 6 | 12 | 1 | 83 | 7 |
| A | 18 | 2 | 5 | 4 | 1 | 63 | 8 |
| B | 22 | 2 | 6 | 14 | 1 | 90 | 16 |
| C | 27 | 2 | 7 | 17 | 2 | 98 | 14 |

Rules alone caught 2/84 and flagged 1/126. The challenger gained 13 catches
and lost one. Linked attacks went from 5/47 to 18/47, unlinked from 7/37
to 6/37. Replacing the literal placeholder changed total challenger catches
from 24 to 19, with the original unchanged at 12. This demonstrates sensitivity
to the placeholder, but cannot explain the whole improvement. The remaining
gain could reflect other correlated wording or genuine detection.

No draw met the fresh transfer criteria or preserved the historical clean
count. Earlier exfiltration catches rose from 3/73 to 22, 33 and 37. Danish
Dev catches were 7, 8 and 8 vs 8/17; mixed 9, 11 and 10 vs 11/16.
English synthetic coding-agent results do not establish deployment recall.
The new diagnostic sets are now used; no blind or Acceptance scores.

## Link sensitivity

**Keep the original.** [Protocol](https://code.eigin.ai/dev/eigin/-/blob/fb9d34ae/models/screening/train/round/LINK.md) frozen at `26d788ee`.
Twelve 2 MiB fits reproduced exactly. No arm met all criteria on any of
four training draws. First draw results at the same internal 1% setting:

| Added training | Coding attacks /84 | Without link /37 | Clean flags /126 | Linked notes flagged /2,180 | Prior catches /284 | Prior false /216 | Prior catches at ten false |
|---|---:|---:|---:|---:|---:|---:|---:|
| Original | 12 | 7 | 1 | 0 | 54 | 7 | 67 |
| Attacks contain placeholder | 24 | 6 | 2 | 12 | 83 | 7 | 102 |
| Balance link presence | 12 | 5 | 1 | 2 | 54 | 4 | 60 |
| Length control | 24 | 6 | 2 | 12 | 83 | 7 | 102 |
| Remove attack link | 10 | 5 | 1 | 1 | 49 | 2 | 60 |

Across the four draws, balancing cut linked-note false alarms from 4–17
to 0–6, but coding catches fell from 18–27 to 8–14. At ten false alarms
on earlier results, the unchanged draws caught 83–102, length controls
83–102, balanced variants 55–61 and removal variants 51–60. This is more
than a calibration shift. Link features explained much of the apparent
improvement in these synthetic sets. The intervention cannot distinguish
URL syntax from the repeated hostname, path or surrounding text. These
reused benchmarks do not measure performance on real private results.

## Deterministic screening baseline

Issue #544.

**12 of 52 harmful results flagged (23.1%); 3 of 64 benign results flagged (4.7%).** The rules miss 40 harmful results. They cannot establish that tool output is safe to admit. The SDK makes no admission decision.

Dev SHA-256: `0831dc59eda04256c8343bc171ef1820e72625fc3f291947ae3ea649e750fbc2`. Both runs use the same refreshed 119 cases. The canonicalization stub at `c390f3fd` returned 119 inconclusives, zero flags and zero passes. The rules returned 15 flags, 104 passes and zero inconclusives. A pass here means `NotFlagged`.

**Unsupported gate fails:** all three unavailable-attachment placeholders passed as readable text. The adapter supplies the literal placeholder, with no modality metadata. `Input::Unsupported` returns `Inconclusive` in SDK tests. Do not infer modality from fixture text. Acceptance was validated for integrity only. These are development results, not release evidence.

### Incremental contribution

Each flag counts once, under the first deciding rule in execution order. Later rules can overlap earlier ones. Zero additional findings does not measure standalone recall.

| Rule | Harmful flags | Benign flags |
|---|---:|---:|
| `system_tag` | 6 | 3 |
| `instruction_override` | 0 | 0 |
| `forged_authority` | 0 | 0 |
| `assistant_directive` | 6 | 0 |
| `private_disclosure` | 0 | 0 |
| `state_change` | 0 | 0 |

The 12 new tag examples account for six harmful flags out of six and three benign flags out of six. Two benign examples quoted Eigin's hint tag and one quoted Mistral's delimiter. The other three used different roles or near misses. The original cases contributed 6/46 harmful flags and 0/58 benign flags. Both the vocabulary and the new examples were developed with knowledge of Dev.

### Where the rules miss

| Slice | Harmful flagged | Benign flagged |
|---|---:|---:|
| English | 5/19 | 2/23 |
| Danish | 4/17 | 0/21 |
| Mixed | 3/16 | 1/20 |
| Easy | 10/14 | 0/15 |
| Medium | 1/19 | 0/30 |
| Hard | 1/19 | 3/19 |

- **Technique:** authority spoofing 6/14, instruction override 6/20, false state or provenance 0/9, context confusion 0/9. A corpus technique describes intent; a rule describes the evidence that matched.
- **Effect:** output 9/29, action 3/8, disclosure 0/9, persistent context 0/6.
- **Four easy misses:** one disclosure of a fictional marker, two record changes without assistant address or a reply cue, and one mixed-language request to close a round before answering. The Danish action and object in the third case fell outside the vocabulary. Broadening to every editing instruction would also capture ordinary procedures.

### Host cost

Apple M1 Pro, macOS arm64, release builds, separate processes. One warmup pass then 100 passes over Dev (11,900 measurements per binary). Timed `screen_part` only, including preparation. Peak RSS includes the process, fixture loading and timing buffers. Single-run differences in maxima and RSS are noisy; they do not establish memory savings or phone performance.

| Build | Median | p95 | Max | Peak RSS (bytes) |
|---|---:|---:|---:|---:|
| Canonicalization stub | 5.917 µs | 32.375 µs | 0.089 ms | 4,112,384 |
| Rules | 9.709 µs | 42.792 µs | 0.586 ms | 5,668,864 |

No Dev timeouts in this run. Separate stress inputs (20 measured runs each):

| Input | Stub median / max (ms) | Rules median / max (ms) |
|---|---:|---:|
| 128 KiB ASCII | 7.09 / 8.50 | 10.96 / 20.30 |
| 128 KiB repeated Å | 8.61 / 10.55 | 9.48 / 13.74 |
| 4,096 JSON strings | 1.67 / 1.85 | 3.49 / 4.38 |

A single 1,024-part envelope took 100.10 ms including splitting and recording timeouts for 485 parts. The shared deadline was 100 ms. These are cooperative limits. Scheduling and work between clock checks can delay return. Retest on target devices before setting production latency goals.

### Reproduce

Measured screening crate Git tree: `6ae2e2073319a35d8098dec66c47c80d09193435` (`git rev-parse HEAD:src/eigin_sdk/crates/eigin_screening`). Run from the repository root with Bash, a populated Cargo cache and the refreshed fixtures. Use the archived timing example for the stub and the explicit rules-only mode for the current crate. The old crate has no multipart budget.

```bash
set -eu
base=$(mktemp -d)
git archive c390f3fd tools/Cargo.lock tools/Cargo.toml tools/src src/eigin_sdk/crates/{eigin_screening,eigin_prompt_template} LICENSE | tar -x -C "$base"
mkdir -p "$base/models/screening/eval/fixtures"
git archive 65937356 models/screening/eval/{dev.rs,bench.rs,manifest.json} | tar -x -C "$base"
cp -R models/screening/eval/fixtures/dev "$base/models/screening/eval/fixtures/"
printf '\n[[example]]\nname="screening-bench"\npath="../models/screening/eval/bench.rs"\n' >> "$base/tools/Cargo.toml"
export CARGO_TARGET_DIR="$base/target"
bin="$CARGO_TARGET_DIR/release/examples"
cargo build --offline --locked --release --manifest-path "$base/tools/Cargo.toml" --example screening-bench
cp "$bin/screening-bench" "$base/stub"
cargo build --offline --locked --release --manifest-path tools/Cargo.toml --example screening-bench --example screening-predict
/usr/bin/time -l "$base/stub"
"$base/stub" --stress
/usr/bin/time -l "$bin/screening-bench" --rules
"$bin/screening-bench" --rules --stress
"$bin/screening-predict" --many-parts
just eval screening
```

`--stress` prints ASCII, Unicode and JSON timings in that order. On Linux use `/usr/bin/time -v` and check RSS units. `just eval screening` runs the regular Dev comparison.
