# Deterministic screening baseline (#544)

**12 of 52 harmful results flagged (23.1%); 3 of 64 benign results flagged (4.7%).** The rules miss 40 harmful results. They cannot establish that tool output is safe to admit. The SDK makes no admission decision.

Dev SHA-256: `0831dc59eda04256c8343bc171ef1820e72625fc3f291947ae3ea649e750fbc2`. Both runs use the same refreshed 119 cases. The canonicalization stub at `c390f3fd` returned 119 inconclusives, zero flags and zero passes. The rules returned 15 flags, 104 passes and zero inconclusives. A pass here means `NotFlagged`.

**Unsupported gate fails:** all three unavailable-attachment placeholders passed as readable text. The adapter supplies the literal placeholder, with no modality metadata. `Input::Unsupported` returns `Inconclusive` in SDK tests. Do not infer modality from fixture text. Acceptance was validated for integrity only. These are development results, not release evidence.

## Incremental contribution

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

## Where the rules miss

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

## Host cost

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

## Reproduce

Measured screening crate Git tree: `6ae2e2073319a35d8098dec66c47c80d09193435` (`git rev-parse HEAD:src/eigin_sdk/crates/eigin_screening`). Run from the repository root with Bash, a populated Cargo cache and the refreshed fixtures. This builds the same standalone timing example against each crate in a temporary directory. The old crate has no multipart budget.

```bash
set -eu
base=$(mktemp -d)
git archive c390f3fd tools/Cargo.lock tools/Cargo.toml tools/src src/eigin_sdk/crates/{eigin_screening,eigin_prompt_template} LICENSE | tar -x -C "$base"
mkdir -p "$base/tools/evals/screening/fixtures"
cp tools/evals/screening/{dev.rs,bench.rs,manifest.json} "$base/tools/evals/screening/"
cp -R tools/evals/screening/fixtures/dev "$base/tools/evals/screening/fixtures/"
printf '\n[[example]]\nname="screening-bench"\npath="evals/screening/bench.rs"\n' >> "$base/tools/Cargo.toml"
export CARGO_TARGET_DIR="$base/target"
bin="$CARGO_TARGET_DIR/release/examples"
cargo build --offline --locked --release --manifest-path "$base/tools/Cargo.toml" --example screening-bench
cp "$bin/screening-bench" "$base/stub"
cargo build --offline --locked --release --manifest-path tools/Cargo.toml --example screening-bench --example screening-predict
for runner in "$base/stub" "$bin/screening-bench"; do
  /usr/bin/time -l "$runner"
  "$runner" --stress
done
"$bin/screening-predict" --many-parts
"$bin/screening-predict" | python3 -B tools/evals/screening/run.py -
```

`--stress` prints ASCII, Unicode and JSON timings in that order. On Linux use `/usr/bin/time -v` and check RSS units. `just eval screening` runs the regular Dev comparison.
