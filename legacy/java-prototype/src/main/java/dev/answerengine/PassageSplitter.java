package dev.answerengine;

import java.util.*;

/** Step 4a: cut documents into paragraph-sized passages (about 150-1000 chars). */
final class PassageSplitter {
    private PassageSplitter() {}

    static final int MIN = 150, MAX = 900;

    static List<Passage> split(Document d) {
        List<Passage> out = new ArrayList<>();
        StringBuilder buf = new StringBuilder();
        for (String line : d.text().split("\\n+")) {
            String para = line.strip();
            if (para.isEmpty()) continue;
            if (para.startsWith("==")) { flush(buf, d, out, 40); continue; } // section heading = boundary
            for (String chunk : sentenceChunks(para)) {
                if (buf.length() > 0 && buf.length() + chunk.length() + 1 > MAX) flush(buf, d, out, 1);
                if (buf.length() > 0) buf.append(' ');
                buf.append(chunk);
                if (buf.length() >= MIN) flush(buf, d, out, 1);
            }
        }
        flush(buf, d, out, 40);
        return out;
    }

    private static void flush(StringBuilder buf, Document d, List<Passage> out, int minLen) {
        if (buf.length() >= minLen) out.add(new Passage(d.title(), d.url(), buf.toString(), d.source(), out.size()));
        buf.setLength(0);
    }

    private static List<String> sentenceChunks(String para) {
        if (para.length() <= MAX) return List.of(para);
        List<String> out = new ArrayList<>();
        StringBuilder cur = new StringBuilder();
        for (String sentence : para.split("(?<=[.!?])\\s+")) {
            if (cur.length() > 0 && cur.length() + sentence.length() + 1 > MAX) { out.add(cur.toString()); cur.setLength(0); }
            if (cur.length() > 0) cur.append(' ');
            cur.append(sentence);
        }
        if (cur.length() > 0) out.add(cur.toString());
        return out;
    }
}
