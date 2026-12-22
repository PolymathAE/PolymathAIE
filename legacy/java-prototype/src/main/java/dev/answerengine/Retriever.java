package dev.answerengine;

import java.util.*;
import java.util.concurrent.*;

/** The whole retrieval path: analyze -> parallel fetch -> split -> rank. No LLM yet. */
final class Retriever {
    record Result(QueryAnalyzer.QueryAnalysis analysis, List<Bm25.Scored> top,
                  int documents, int passages, long fetchMs, long rankMs) {}

    private final List<SourceAdapter> adapters;

    Retriever(List<SourceAdapter> adapters) { this.adapters = adapters; }

    /**
     * Priors on top of BM25. "What is X?" is almost always answered in the article's lead,
     * and a passage from an article whose title is the topic of the question is more trustworthy.
     */
    private static List<Bm25.Scored> rerank(List<Bm25.Scored> in, QueryAnalyzer.QueryAnalysis qa,
                                            List<String> qTokens, int k) {
        Set<String> q = new HashSet<>(qTokens);
        boolean leadMatters = qa.type() == QueryAnalyzer.Type.DEFINITION || qa.type() == QueryAnalyzer.Type.FACT;
        List<Bm25.Scored> out = new ArrayList<>(in.size());
        for (Bm25.Scored s : in) {
            double score = s.score();
            Passage p = s.passage();
            if (leadMatters && p.index() == 0) score *= 1.6;
            List<String> title = Text.tokens(p.docTitle());
            if (!title.isEmpty() && q.containsAll(title)) score *= 1.3;
            if (p.text().length() < 60) score *= 0.5; // fragments like "There are three types:"
            out.add(new Bm25.Scored(p, score));
        }
        out.sort(Comparator.comparingDouble(Bm25.Scored::score).reversed());
        return out.size() > k ? out.subList(0, k) : out;
    }

    Result retrieve(String question, int k) {
        var qa = QueryAnalyzer.analyze(question);

        long t0 = System.nanoTime();
        List<CompletableFuture<List<Document>>> futures = new ArrayList<>();
        for (SourceAdapter a : adapters) {
            futures.add(CompletableFuture.supplyAsync(() -> {
                try { return a.fetch(qa); }
                catch (Exception e) { System.err.println("[" + a.name() + "] " + e.getMessage()); return List.<Document>of(); }
            }, Http.EXEC).orTimeout(8, TimeUnit.SECONDS).exceptionally(e -> List.<Document>of()));
        }
        List<Document> docs = new ArrayList<>();
        for (var f : futures) docs.addAll(f.join());
        long t1 = System.nanoTime();

        List<Passage> passages = new ArrayList<>();
        for (Document d : docs) passages.addAll(PassageSplitter.split(d));
        List<String> qTokens = Text.tokens(qa.searchQuery());
        List<Bm25.Scored> top = rerank(Bm25.rank(passages, qTokens, Integer.MAX_VALUE), qa, qTokens, k);
        long t2 = System.nanoTime();

        return new Result(qa, top, docs.size(), passages.size(), (t1 - t0) / 1_000_000, (t2 - t1) / 1_000_000);
    }
}
