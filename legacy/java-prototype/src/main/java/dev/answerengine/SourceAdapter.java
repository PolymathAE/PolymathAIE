package dev.answerengine;

import java.util.List;

/** One source of live data (Wikipedia, Stack Exchange, a local folder...). Community-extendable. */
public interface SourceAdapter {
    String name();
    List<Document> fetch(QueryAnalyzer.QueryAnalysis query) throws Exception;
}
