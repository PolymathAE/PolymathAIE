package dev.answerengine;

import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Semaphore;

/** Keyless source: Wikipedia search, then the plain-text article for each hit, fetched in parallel. */
public final class WikipediaAdapter implements SourceAdapter {
    private static final String API = "https://en.wikipedia.org/w/api.php";
    /** Be polite: at most 3 article downloads in flight at once. */
    private static final Semaphore LIMIT = new Semaphore(3);
    private final int hits;

    public WikipediaAdapter(int hits) { this.hits = hits; }

    @Override public String name() { return "wikipedia"; }

    @Override
    public List<Document> fetch(QueryAnalyzer.QueryAnalysis q) throws Exception {
        String url = API + "?action=query&list=search&format=json&srlimit=" + hits + "&srsearch=" + enc(q.searchQuery());
        Object root = Json.parse(Http.get(url));
        List<Object> found = Json.arr(Json.obj(Json.obj(root).get("query")).get("search"));

        List<CompletableFuture<Document>> futures = new ArrayList<>();
        for (Object h : found) {
            String title = Json.str(Json.obj(h).get("title"));
            futures.add(CompletableFuture.supplyAsync(() -> page(title), Http.EXEC));
        }
        List<Document> out = new ArrayList<>();
        for (var f : futures) { Document d = f.join(); if (d != null) out.add(d); }
        return out;
    }

    private Document page(String title) {
        try {
            LIMIT.acquire();
            String url = API + "?action=query&prop=extracts&explaintext=1&redirects=1&format=json&titles=" + enc(title);
            Object root = Json.parse(Http.get(url));
            Map<String, Object> pages = Json.obj(Json.obj(Json.obj(root).get("query")).get("pages"));
            for (Object p : pages.values()) {
                String text = Json.str(Json.obj(p).get("extract"));
                if (!text.isBlank())
                    return new Document(title, "https://en.wikipedia.org/wiki/" + enc(title.replace(' ', '_')), text, name());
            }
        } catch (Exception e) {
            System.err.println("[wikipedia] " + title + ": " + e.getMessage());
        } finally {
            LIMIT.release();
        }
        return null;
    }

    private static String enc(String s) { return URLEncoder.encode(s, StandardCharsets.UTF_8); }
}
