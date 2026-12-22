package dev.answerengine;

import java.nio.file.*;
import java.util.*;

/**
 * Retrieval benchmark. File format (TSV): question <TAB> acceptable1|acceptable2|...
 * A question is a HIT at rank r if one of the top-k passages contains any acceptable string.
 */
final class Eval {
    private Eval() {}

    /** Pause between questions so live sources don't rate-limit us. Set EVAL_DELAY_MS=0 for offline runs. */
    private static final long DELAY_MS = Long.parseLong(System.getenv().getOrDefault("EVAL_DELAY_MS", "1500"));

    static void run(Retriever retriever, Path file, int k) throws Exception {
        int total = 0, hit1 = 0, hitK = 0;
        long fetch = 0, rank = 0;
        for (String line : Files.readAllLines(file)) {
            if (line.isBlank() || line.startsWith("#")) continue;
            String[] cols = line.split("\t");
            String question = cols[0];
            List<String> accepted = Arrays.stream(cols[1].split("\\|")).map(String::toLowerCase).toList();

            if (total > 0) Thread.sleep(DELAY_MS);
            var res = retriever.retrieve(question, k);
            int hitRank = 0;
            for (int i = 0; i < res.top().size() && hitRank == 0; i++) {
                String text = res.top().get(i).passage().text().toLowerCase();
                for (String a : accepted) if (text.contains(a)) { hitRank = i + 1; break; }
            }
            total++;
            if (hitRank == 1) hit1++;
            if (hitRank > 0) hitK++;
            fetch += res.fetchMs();
            rank += res.rankMs();
            System.out.printf("%-4s %-60s passages=%-4d fetch=%dms rank=%dms%n",
                hitRank > 0 ? "#" + hitRank : "MISS", trunc(question, 60), res.passages(), res.fetchMs(), res.rankMs());
        }
        if (total == 0) { System.out.println("No questions found."); return; }
        System.out.printf("%nQuestions: %d | hit@1: %.0f%% | hit@%d: %.0f%% | avg fetch: %dms | avg rank: %dms%n",
            total, 100.0 * hit1 / total, k, 100.0 * hitK / total, fetch / total, rank / total);
    }

    private static String trunc(String s, int n) { return s.length() <= n ? s : s.substring(0, n - 1) + "…"; }
}
