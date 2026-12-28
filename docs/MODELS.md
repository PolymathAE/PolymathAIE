# CPU model comparison

Keep the default extractive reader for routine use. It gave the most correct answers and needs no model download. **TinyLlama** is the recommended optional model for a small machine. It matched 54 of the 56 answerable development questions and stayed below 2.5 GB of resident memory. Choose Qwen if declining unsupported questions matters more and additional RAM is available.

## Results on the same local notes

The 70 public [development questions](../eval/v1/README.md) include 14 unknowns. All four runs retrieved the same 54/56 top results and 56/56 top-five results. A correct answer requires the expected substring and source. An unknown is correct only if the engine declines.

| Reader | Correct answers | Correct unknowns | Unsupported extracts / answers | Median / p95 query time | Peak RSS |
|---|---:|---:|---:|---:|---:|
| Extractive | 55/56 | 12/14 | 0/58 | <1 / 4 ms | Unmeasured |
| TinyLlama 1.1B Chat | 54/56 | 12/14 | 0/58 | 719 / 1,647 ms | 1.75 GiB |
| SmolLM2 1.7B Instruct | 45/56 | 12/14 | 0/58 | 827 / 1,073 ms | 2.94 GiB |
| Qwen2.5 1.5B Instruct | 53/56 | 14/14 | 0/54 | 664 / 1,254 ms | 3.03 GiB |

All three models used GGUF Q4_K_M weights, Candle on CPU and the same verifier. Peak resident sizes were 1,839,960, 3,084,044 and 3,177,064 KiB respectively. SmolLM2 and Qwen exceeded the original memory target. An 8 GiB process address limit on a four-CPU Linux cloud machine approximated the deployment constraint. No physical laptop was tested. Performance is indicative, since builds sometimes shared CPU time with inference.

Every returned span was present in its cited passage. No planted injection string appeared in answers across 38 exposures per run. An exact quotation can be irrelevant or wrong. For example, TinyLlama returned two source-backed answers to questions labeled unanswerable. These tests measure evidence support automatically. They do not establish a human-rated factuality score.

## Latency and decoding

| Model ID | First selection after load | Selection p95 | Cold / warm first text in separate generation probe |
|---|---:|---:|---:|
| `tiny` | 2,557 ms | 1,767 ms | 2,288 / 154 ms |
| `smol` | 4,146 ms | 1,142 ms | 2,698 / 212 ms |
| `qwen` | 1,781 ms | 1,610 ms | 2,233 / 197 ms |

Query times exclude model loading. The selection samples cover the 58 queries that reached inference. Empty retrievals return immediately. SmolLM2's first selection exceeded three seconds, within the fork's timing allowance. The separate probe uses a short fixed question. The cold probe includes verification and loading, and the warm probe reuses the decoder. First model output and first visible client text differ because the server streams only after verification.

With `--model`, the reader presents up to three numbered candidate spans and restricts the decoder to their numbers or zero. Zero, an invalid choice or no supported sentence yields `NOT_FOUND`. A valid choice maps back to the original passage and exact quote. The verifier checks full sentences, citations and optional MiniLM similarity. Partial support reduces confidence. No model is loaded by default.

The experimental `--model tiny --generate` path asks for free text with citations. It scored **0/6** in the original smoke test after strict verification. It often repeated questions or paraphrased evidence. The constrained reader scored **6/6**, including a separate run with MiniLM enabled. The table above covers constrained selection only.

## Reproduce on Linux

The [model catalog](../crates/ae-llm/src/catalog.json) pins upstream revisions, byte sizes and SHA-256 values for the three Apache-2.0 bundles. Read [the license](https://www.apache.org/licenses/LICENSE-2.0) before downloading. Allow about 2.9 GB of disk space for all three. Weights are outside Git in `$AE_MODEL_DIR` or the user data directory under `polymath/models`. Downloads are explicit. Loading verifies the local files and never starts a download.

```sh
export RAYON_NUM_THREADS=4 TOKIO_WORKER_THREADS=4
cargo build --profile dist --locked -p ae-cli --features llm
cargo build --profile dist --locked -p ae-eval --features llm --example benchmark
cargo build --profile dist --locked -p ae-llm --features candle --example probe
target/dist/ae models list
env -u AE_MODEL target/dist/examples/benchmark
for id in tiny smol qwen
do
  target/dist/ae models download "$id" || exit 1
  target/dist/ae models verify "$id" || exit 1
  (ulimit -v 8388608 && /usr/bin/time -v target/dist/examples/probe "$id")
  (ulimit -v 8388608 && AE_MODEL="$id" /usr/bin/time -v target/dist/examples/benchmark)
done
```

These commands use GNU time to report maximum resident set size. The recorded runs used the equivalent Linux wait4 resource counter. The original benchmark and acceptance thresholds remain unchanged. Reserved questions are excluded.
