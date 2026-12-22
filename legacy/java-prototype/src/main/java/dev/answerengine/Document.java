package dev.answerengine;

/** A fetched page or article, before it is split into passages. */
public record Document(String title, String url, String text, String source) {}
