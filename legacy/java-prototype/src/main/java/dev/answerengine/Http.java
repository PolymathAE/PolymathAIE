package dev.answerengine;

import java.io.IOException;
import java.net.URI;
import java.net.http.*;
import java.time.Duration;
import java.util.concurrent.*;

/** Shared HTTP client. Virtual threads make "fire 20 requests at once" cheap in memory. */
final class Http {
    private Http() {}

    static final ExecutorService EXEC = Executors.newVirtualThreadPerTaskExecutor();

    private static final HttpClient CLIENT = HttpClient.newBuilder()
        .connectTimeout(Duration.ofSeconds(4))
        .followRedirects(HttpClient.Redirect.NORMAL)
        .executor(EXEC)
        .build();

    /** Set ANSWER_ENGINE_UA to e.g. "answer-engine/0.1 (https://github.com/you/repo; you@mail.com)" - Wikipedia asks for contact info. */
    private static final String UA = System.getenv().getOrDefault("ANSWER_ENGINE_UA",
        "answer-engine-prototype/0.1 (open-source research prototype)");

    static String get(String url) throws Exception {
        HttpRequest req = HttpRequest.newBuilder(URI.create(url))
            .timeout(Duration.ofSeconds(6))
            .header("User-Agent", UA)
            .GET().build();
        for (int attempt = 0; ; attempt++) {
            HttpResponse<String> resp = CLIENT.send(req, HttpResponse.BodyHandlers.ofString());
            int sc = resp.statusCode();
            if ((sc == 429 || sc == 503) && attempt < 3) {
                long wait = 500L << attempt; // 0.5s, 1s, 2s
                String ra = resp.headers().firstValue("Retry-After").orElse("");
                if (ra.matches("\\d+")) wait = Math.min(5000, Long.parseLong(ra) * 1000);
                Thread.sleep(wait);
                continue;
            }
            if (sc / 100 != 2) throw new IOException("HTTP " + sc + " for " + url);
            return resp.body();
        }
    }
}
