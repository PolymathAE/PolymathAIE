package dev.answerengine;

import java.nio.file.*;
import java.util.*;
import java.util.stream.Stream;

/** Offline source: every .txt file in a folder is a document. Lets you test ranking without a network. */
public final class LocalDirAdapter implements SourceAdapter {
    private final Path dir;

    public LocalDirAdapter(Path dir) { this.dir = dir; }

    @Override public String name() { return "local"; }

    @Override
    public List<Document> fetch(QueryAnalyzer.QueryAnalysis q) throws Exception {
        List<Document> docs = new ArrayList<>();
        try (Stream<Path> files = Files.list(dir)) {
            for (Path f : files.filter(p -> p.toString().endsWith(".txt")).sorted().toList()) {
                String name = f.getFileName().toString().replaceAll("\\.txt$", "");
                docs.add(new Document(name, f.toUri().toString(), Files.readString(f), name()));
            }
        }
        return docs;
    }
}
