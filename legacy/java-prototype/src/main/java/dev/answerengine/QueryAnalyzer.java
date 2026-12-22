package dev.answerengine;

import java.util.List;
import java.util.Locale;

/** Step 1: understand the question with plain rules (no model). */
final class QueryAnalyzer {
    private QueryAnalyzer() {}

    enum Type { DEFINITION, HOWTO, COMPARISON, WHY, FACT }

    record QueryAnalysis(String raw, List<String> keywords, String searchQuery, Type type) {}

    static QueryAnalysis analyze(String question) {
        String q = question.toLowerCase(Locale.ROOT).strip();
        Type type;
        if (q.contains(" vs ") || q.contains("versus") || q.contains("difference between") || q.startsWith("compare")) type = Type.COMPARISON;
        else if (q.startsWith("how do") || q.startsWith("how to") || q.startsWith("how can") || q.startsWith("how does")) type = Type.HOWTO;
        else if (q.startsWith("why")) type = Type.WHY;
        else if (q.startsWith("what is") || q.startsWith("what are") || q.startsWith("define") || q.endsWith("mean?") || q.endsWith("meaning")) type = Type.DEFINITION;
        else type = Type.FACT;
        List<String> kw = Text.keywords(question);
        return new QueryAnalysis(question, kw, String.join(" ", kw), type);
    }
}
