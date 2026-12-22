package dev.answerengine;

import java.util.*;

/** Step 4b: classic BM25 over the passages we just fetched. Built per question, lives only in memory. */
final class Bm25 {
    private Bm25() {}

    record Scored(Passage passage, double score) {}

    private static final double K1 = 1.5, B = 0.75;

    static List<Scored> rank(List<Passage> passages, List<String> queryTokens, int k) {
        int n = passages.size();
        if (n == 0) return List.of();

        List<Map<String, Integer>> tfs = new ArrayList<>(n);
        int[] len = new int[n];
        Map<String, Integer> df = new HashMap<>();
        double totalLen = 0;
        for (int i = 0; i < n; i++) {
            Map<String, Integer> tf = new HashMap<>();
            List<String> toks = Text.tokens(passages.get(i).scoringText());
            for (String t : toks) tf.merge(t, 1, Integer::sum);
            for (String t : tf.keySet()) df.merge(t, 1, Integer::sum);
            tfs.add(tf);
            len[i] = toks.size();
            totalLen += len[i];
        }
        double avgLen = Math.max(1, totalLen / n);
        Set<String> uniqueQuery = new LinkedHashSet<>(queryTokens);

        List<Scored> scored = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            double score = 0;
            for (String t : uniqueQuery) {
                int f = tfs.get(i).getOrDefault(t, 0);
                if (f == 0) continue;
                int d = df.get(t);
                double idf = Math.log(1 + (n - d + 0.5) / (d + 0.5));
                score += idf * (f * (K1 + 1)) / (f + K1 * (1 - B + B * len[i] / avgLen));
            }
            if (score > 0) scored.add(new Scored(passages.get(i), score));
        }
        scored.sort(Comparator.comparingDouble(Scored::score).reversed());
        return scored.size() > k ? scored.subList(0, k) : scored;
    }
}
