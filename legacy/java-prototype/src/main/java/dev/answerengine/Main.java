package dev.answerengine;

import java.nio.file.*;
import java.util.*;

/**
 * Usage:
 *   ask  "question"      [--corpus DIR]   print the top passages for a question
 *   eval questions.tsv   [--corpus DIR]   measure hit@1 / hit@5 retrieval quality
 * Without --corpus the live Wikipedia adapter is used.
 */
public final class Main {
    public static void main(String[] args) throws Exception {
        List<String> pos = new ArrayList<>();
        Path corpus = null;
        for (int i = 0; i < args.length; i++) {
            if (args[i].equals("--corpus") && i + 1 < args.length) corpus = Path.of(args[++i]);
            else pos.add(args[i]);
        }
        if (pos.size() < 2) { System.out.println("usage: ask \"question\" | eval questions.tsv  [--corpus DIR]"); return; }

        List<SourceAdapter> adapters = new ArrayList<>();
        if (corpus != null) adapters.add(new LocalDirAdapter(corpus));
        else adapters.add(new WikipediaAdapter(5));
        Retriever retriever = new Retriever(adapters);

        switch (pos.get(0)) {
            case "ask" -> ask(retriever, String.join(" ", pos.subList(1, pos.size())));
            case "eval" -> Eval.run(retriever, Path.of(pos.get(1)), 5);
            default -> System.out.println("unknown command: " + pos.get(0));
        }
        System.exit(0);
    }

    private static void ask(Retriever retriever, String question) {
        var res = retriever.retrieve(question, 5);
        System.out.printf("type=%s keywords=%s%n", res.analysis().type(), res.analysis().keywords());
        System.out.printf("docs=%d passages=%d fetch=%dms rank=%dms%n%n", res.documents(), res.passages(), res.fetchMs(), res.rankMs());
        int i = 1;
        for (var s : res.top()) {
            System.out.printf("[%d] score=%.2f  %s%n    %s%n    %s%n%n", i++, s.score(), s.passage().docTitle(), s.passage().url(), s.passage().text());
        }
        if (res.top().isEmpty()) System.out.println("No passages found.");
    }
}
