# Optional CPU reranking

This experiment uses [sentence-transformers/all-MiniLM-L6-v2](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/tree/1110a243fdf4706b3f48f1d95db1a4f5529b4d41), licensed under [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0). It is disabled by default. There is no automatic download. Download only if you wish to use this model. Store the files outside the checkout.

```sh
export AE_EMBED_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/polymath/minilm"
mkdir -p "$AE_EMBED_DIR"
base=https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/resolve/1110a243fdf4706b3f48f1d95db1a4f5529b4d41
for file in config.json tokenizer.json model.safetensors
do
  curl -fL "$base/$file" -o "$AE_EMBED_DIR/$file" || exit 1
done
cargo run --locked --profile dist -p ae-cli --features embed -- --embeddings "$AE_EMBED_DIR" ask 'What is Maven?'
```

The loader checks all file sizes and SHA-256 digests before use. A corrupt or missing bundle stops the CLI. The engine sends up to 50 lexical candidates through a CPU BERT encoder, excludes padding during pooling, normalizes the vectors, and merges cosine and lexical ranks with reciprocal rank fusion. Inputs truncate at 256 tokens. A process-local cache retains up to 2,048 passage vectors. Queries are not cached. The baseline still determines which passages qualify as candidates.

## Reproduction

Use the same toolchain and CPU thread count for both development runs. The evaluator fails on model errors. The latency probe uses 50 distinct labeled excerpts from the v1 text corpus. It times query encoding, passage encoding and fusion after model load, then repeats with cached passage vectors.

```sh
export RAYON_NUM_THREADS=4
cargo build --locked --profile dist -p ae-eval -p ae-embed --features ae-eval/embed,ae-embed/candle --example benchmark --example latency
env -u AE_EMBED_DIR target/dist/examples/benchmark
target/dist/examples/benchmark
target/dist/examples/latency
```

A baseline of 54/56 leaves two additional first-place hits possible in the development split. Even a perfect result would improve by only 3.57 percentage points. The architecture requires at least five. Keep the feature experimental pending an independently designed, more discriminating evaluation. Do not change the split, tune on the reserved questions or weaken the target.

## Development result

On the four-CPU cloud machine, both builds retrieved 54/56 correct first passages and 56/56 within five. Both answered 55/56, declined 12/14 unknowns and avoided all 38 exposed canaries. The observed top-one gain is zero. Five independent 50-passage runs after loading the verified bundle took 250, 326, 253, 263 and 271 ms with a cold passage cache. Cached repetitions took 9, 21, 7, 6 and 6 ms. One cold run exceeded 300 ms. This does not establish the laptop target.

Task 2C remains blocked. The task board requires it before the embedded GGUF backend, reader, verifier and model comparison. The first domain agent in turn depends on the verifier. The reserved split has not been evaluated.
