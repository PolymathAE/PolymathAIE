package dev.answerengine;

import java.util.*;
import java.util.regex.*;

/** Tokenizing, stop-words and a very light stemmer shared by the analyzer and the ranker. */
final class Text {
    private Text() {}

    static final Set<String> STOP = Set.of(
        "a","an","the","is","are","was","were","be","been","am","do","does","did","of","to","in","on","at",
        "for","from","by","with","and","or","but","not","no","it","its","this","that","these","those",
        "what","which","who","whom","whose","when","where","why","how","can","could","should","would",
        "will","shall","may","might","i","you","he","she","we","they","me","my","your","our","their",
        "as","so","if","than","then","there","about","into","over","between","vs","versus","use","using");

    private static final Pattern WORD = Pattern.compile("[a-z0-9]+(?:[.#+][a-z0-9]+)*");

    /** Lowercased words with stop-words removed (not stemmed). */
    static List<String> keywords(String s) {
        List<String> out = new ArrayList<>();
        Matcher m = WORD.matcher(s.toLowerCase(Locale.ROOT));
        while (m.find()) if (!STOP.contains(m.group())) out.add(m.group());
        return out;
    }

    /** Keywords, stemmed - what BM25 actually compares. */
    static List<String> tokens(String s) {
        List<String> out = new ArrayList<>();
        for (String k : keywords(s)) out.add(stem(k));
        return out;
    }

    static String stem(String w) {
        if (w.length() > 4 && w.endsWith("ies")) return w.substring(0, w.length() - 3) + "y";
        if (w.length() > 5 && w.endsWith("ing")) return w.substring(0, w.length() - 3);
        if (w.length() > 4 && w.endsWith("ed")) return w.substring(0, w.length() - 2);
        if (w.length() > 3 && w.endsWith("s") && !w.endsWith("ss")) return w.substring(0, w.length() - 1);
        return w;
    }
}
