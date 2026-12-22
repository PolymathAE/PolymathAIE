package dev.answerengine;

/** A small chunk of a document (roughly one paragraph) - the unit we rank and later hand to the LLM. */
public record Passage(String docTitle, String url, String text, String source, int index) {
    /** Text used for scoring: the title is included so "Java" in a title boosts its passages. */
    public String scoringText() { return docTitle + " " + text; }
}
