# Legacy Java prototype (reference only)

Reference behavior for the Rust port (task 0C/0D/0E). Delete after the Phase 0 parity gate passes.

Measured results to reproduce or beat:
- Offline: `eval/questions-offline.tsv` on `eval/corpus/` → 6/6 hit@1.
- Live Wikipedia (`eval/questions-wikipedia.tsv`, 10 questions): hit@1 8/10, hit@5 10/10, rank ≈ 30 ms, fetch ≈ 2.4 s.

Key behaviors to port: tokenizer keeps `.`, `#`, `+` inside tokens; light stemmer; passage splitter 150–900 chars with heading boundaries; BM25 k1=1.5 b=0.75 with title in scoring text; rerank priors (lead ×1.6 for definition/fact, title match ×1.3, fragment <60 chars ×0.5); Wikipedia fetch: 429/503 retry with Retry-After, max 3 concurrent article downloads, polite User-Agent.
