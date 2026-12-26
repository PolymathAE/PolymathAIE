#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Rule-based query understanding, entity extraction, rewrites, and source routing.
//!
//! Classification ports `dev.answerengine.QueryAnalyzer` and adds `Error` and
//! `Recent` detection without regressing the Java precedence rules.

use once_cell::sync::Lazy;
use regex::Regex;

pub use ae_types::{Query, QuestionType, Router, SourceId};

static IN_YEAR_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"(?i)\bin\s+(?:19|20)\d{2}\b").ok());
static ERROR_RE: Lazy<Option<Regex>> = Lazy::new(|| {
    Regex::new(r"(?i)(?:\bstack\s*trace\b|\b\w*exception\b|\bfix\b|\berrors?\b|\bfail(?:s|ed|ing)?\b|\bcannot\b|\bcan't\b|\bunable\s+to\b|\bthrow(?:s|n)?\b|\bcrash(?:es|ed|ing)?\b)").ok()
});
static STRONG_RECENT_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:latest|recent|newest|now|today)\b").ok());
static RECENT_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:latest|recent|newest|current|now|today)\b").ok());

static QUOTED_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r#"["“]([^"”\n]{1,100})["”]"#).ok());
static ANNOTATION_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"@[A-Za-z_][A-Za-z0-9_]*").ok());
static DOTTED_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)+").ok());
static PLUS_HASH_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"(?:^|[^A-Za-z0-9_])([A-Za-z](?:\+\+|#))").ok());
static CAMEL_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"\b[A-Za-z_][A-Za-z0-9_]*[A-Z][A-Za-z0-9_]*\b").ok());
static ACRONYM_RE: Lazy<Option<Regex>> = Lazy::new(|| Regex::new(r"\b[A-Z]{2,}\b").ok());
static SNAKE_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"\b[A-Za-z_][A-Za-z0-9_]*_[A-Za-z0-9_]+\b").ok());
static YEAR_RE: Lazy<Option<Regex>> = Lazy::new(|| Regex::new(r"\b(?:19|20)\d{2}\b").ok());
static VERSION_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:v|version\s+)?\d+\.\d+(?:\.\d+)*\b").ok());
static PRODUCT_VERSION_RE: Lazy<Option<Regex>> = Lazy::new(|| {
    Regex::new(r"(?i)\b(java|jdk|jre|junit|maven|gradle|python|rust|node|spring|gcc|clang|kotlin|scala|typescript|react|go)\s+\d+(?:\.\d+)*\b").ok()
});
static WORD_SPAN_RE: Lazy<Option<Regex>> = Lazy::new(|| Regex::new(r"[A-Za-z][A-Za-z'’-]*").ok());
static ARXIV_ID_RE: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"\b(?:arxiv:)?\d{4}\.\d{4,5}\b").ok());

static LEADING_QUESTION_RE: Lazy<Option<Regex>> = Lazy::new(|| {
    Regex::new(r"(?i)^\s*(?:what\s+(?:is|are|was|were|does|do|did|will|would|should|can|could|means?)|who\s+(?:is|are|was|were|wrote|developed|invented|discovered|created|founded)|when\s+(?:did|was|were|is|are|will)|where\s+(?:is|are|was|were|did|can)|which\s+[a-z0-9]+\s+(?:is|are|was|were|did|made|has|have)|how\s+(?:do|does|did|to|can|could|would|should|is|are)|why\s+(?:do|does|did|is|are|was|were)|define|compare|difference\s+between|explain|describe|tell\s+me\s+about|list|name)\s+").ok()
});

const QUESTION_WORDS: &[&str] = &[
    "define",
    "definition",
    "compare",
    "comparison",
    "difference",
    "mean",
    "means",
    "meaning",
    "stand",
    "stands",
    "explain",
    "describe",
    "please",
    "tell",
];

const CONNECTORS: &[&str] = &[
    "of", "the", "and", "in", "for", "de", "von", "del", "la", "le", "du", "da",
];

const MAX_ENTITIES: usize = 24;

fn is_error(lower: &str) -> bool {
    ERROR_RE.as_ref().is_some_and(|r| r.is_match(lower))
}

fn is_strong_recent(lower: &str) -> bool {
    STRONG_RECENT_RE.as_ref().is_some_and(|r| r.is_match(lower))
        || IN_YEAR_RE.as_ref().is_some_and(|r| r.is_match(lower))
}

fn is_recent(lower: &str) -> bool {
    RECENT_RE.as_ref().is_some_and(|r| r.is_match(lower))
        || IN_YEAR_RE.as_ref().is_some_and(|r| r.is_match(lower))
}

fn classify(question: &str) -> QuestionType {
    let q = question.trim().to_lowercase();
    if q.contains(" vs ")
        || q.contains("versus")
        || q.contains("difference between")
        || q.starts_with("compare")
    {
        return QuestionType::Comparison;
    }
    if is_error(&q) {
        return QuestionType::Error;
    }
    if q.starts_with("how do")
        || q.starts_with("how to")
        || q.starts_with("how can")
        || q.starts_with("how does")
    {
        return QuestionType::HowTo;
    }
    if q.starts_with("why") {
        return QuestionType::Why;
    }
    let is_definition = q.starts_with("what is")
        || q.starts_with("what are")
        || q.starts_with("define")
        || q.ends_with("mean?")
        || q.ends_with("meaning");
    if is_definition && !is_strong_recent(&q) {
        return QuestionType::Definition;
    }
    if is_strong_recent(&q) {
        return QuestionType::Recent;
    }
    if is_definition {
        return QuestionType::Definition;
    }
    QuestionType::Fact
}

/// Analyzes a question into a [`Query`] using Java-prototype-compatible rules.
///
/// Populates `keywords`, `search_query`, `qtype`, [`entities`], and [`rewrites`].
/// Classification follows the Java precedence (comparison, how-to, why,
/// definition, fact) with `Error` and `Recent` detection layered on top.
pub fn analyze(question: &str) -> Query {
    let keywords = ae_text::keywords(question);
    let search_query = keywords.join(" ");
    let mut q = Query {
        raw: question.to_owned(),
        keywords,
        search_query,
        qtype: classify(question),
        rewrites: Vec::new(),
        entities: Vec::new(),
    };
    q.entities = entities(&q);
    q.rewrites = rewrites(&q);
    q
}

/// Build a focused encyclopedia search for abbreviation and alias lookups.
/// Leave the original query intact for scoring local passages.
pub fn encyclopedia_search(q: &Query) -> String {
    let raw = q.raw.trim_end_matches(['?', '.', '!']).to_lowercase();
    if raw.ends_with(" stand for") || raw.ends_with(" stands for") {
        if let Some(term) = q.rewrites.first() {
            return term.clone();
        }
    }
    if let Some((_, alias)) = raw.split_once(" known as ") {
        let name = alias.trim().trim_start_matches("the ").trim_matches('"');
        if !name.is_empty() && !name.contains('"') {
            return format!("\"{name}\"");
        }
    }
    q.search_query.clone()
}

fn push_unique(out: &mut Vec<String>, value: String) {
    if !value.trim().is_empty() && !out.iter().any(|e| e == &value) {
        out.push(value);
    }
}

/// Produces 0..=3 deterministic alternative search strings:
/// question-word-free keywords, entity-only query, and a quoted topic phrase.
pub fn rewrites(q: &Query) -> Vec<String> {
    let mut out = Vec::with_capacity(3);

    let stripped = LEADING_QUESTION_RE
        .as_ref()
        .map(|r| r.replace(q.raw.trim(), ""))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| q.raw.trim().into());
    let kw = ae_text::keywords(&stripped)
        .into_iter()
        .filter(|w| !QUESTION_WORDS.contains(&w.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    push_unique(&mut out, kw);

    let ent = q.entities.join(" ");
    push_unique(&mut out, ent);

    let mut phrase = LEADING_QUESTION_RE
        .as_ref()
        .map(|r| r.replace(q.raw.trim(), ""))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| q.raw.trim().into())
        .trim_end_matches(['?', '.', '!'])
        .trim()
        .to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = phrase.strip_prefix(article) {
            phrase = rest.to_owned();
            break;
        }
    }
    let phrase = phrase
        .split_whitespace()
        .take(10)
        .collect::<Vec<_>>()
        .join(" ");
    if !phrase.is_empty() {
        push_unique(&mut out, format!("\"{phrase}\""));
    }

    out.truncate(3);
    out
}

fn is_capitalized(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_uppercase() {
        return false;
    }
    let rest: Vec<char> = chars.collect();
    if rest.is_empty() {
        return false;
    }
    rest.iter().any(|c| c.is_lowercase())
        || (word.len() >= 2 && rest.iter().all(|c| c.is_ascii_uppercase()))
}

fn is_connector(word: &str) -> bool {
    CONNECTORS.contains(&word.to_lowercase().as_str())
}

fn is_question_start(word: &str) -> bool {
    let lower = word.to_lowercase();
    ae_text::STOP.contains(lower.as_str()) || QUESTION_WORDS.contains(&lower.as_str())
}

fn capitalized_spans(raw: &str) -> Vec<String> {
    let Some(re) = WORD_SPAN_RE.as_ref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut span: Vec<String> = Vec::new();
    let mut prev_end: Option<usize> = None;

    let flush = |span: &mut Vec<String>, out: &mut Vec<String>| {
        while span.last().is_some_and(|w| is_connector(w)) {
            span.pop();
        }
        while span
            .first()
            .is_some_and(|w| is_connector(w) || is_question_start(w))
        {
            span.remove(0);
        }
        if !span.is_empty() && !is_question_start(&span[0]) {
            out.push(span.join(" "));
        }
        span.clear();
    };

    for m in re.find_iter(raw) {
        let word = m.as_str().trim_matches(['’', '\'', '-']);
        if word.is_empty() {
            continue;
        }
        let contiguous = prev_end.is_some_and(|end| raw[end..m.start()].trim().is_empty())
            && prev_end.is_some_and(|end| {
                !raw[end..m.start()].contains([
                    '(', ')', '[', ']', '"', '“', '”', '@', '.', '/', '\\', '+', '#',
                ])
            });
        if !contiguous {
            flush(&mut span, &mut out);
        }
        prev_end = Some(m.end());
        if is_capitalized(word) || (is_connector(word) && !span.is_empty()) {
            span.push(word.to_owned());
        } else {
            flush(&mut span, &mut out);
        }
    }
    flush(&mut span, &mut out);
    out
}

fn collect_regex_matches(re: &Option<Regex>, text: &str, group: usize, out: &mut Vec<String>) {
    if let Some(r) = re {
        for caps in r.captures_iter(text) {
            if let Some(m) = caps.get(group) {
                push_unique(out, m.as_str().trim().to_owned());
            }
        }
    }
}

/// Extracts capitalized spans, quoted strings, code/identifier-like tokens,
/// and version/year tokens from the query.
pub fn entities(q: &Query) -> Vec<String> {
    let raw = &q.raw;
    let mut out: Vec<String> = Vec::new();

    if let Some(re) = QUOTED_RE.as_ref() {
        for caps in re.captures_iter(raw) {
            if let Some(m) = caps.get(1) {
                push_unique(&mut out, m.as_str().trim().to_owned());
            }
        }
    }
    collect_regex_matches(&PLUS_HASH_RE, raw, 1, &mut out);
    collect_regex_matches(&DOTTED_RE, raw, 0, &mut out);
    collect_regex_matches(&ANNOTATION_RE, raw, 0, &mut out);
    collect_regex_matches(&CAMEL_RE, raw, 0, &mut out);
    collect_regex_matches(&ACRONYM_RE, raw, 0, &mut out);
    collect_regex_matches(&SNAKE_RE, raw, 0, &mut out);
    collect_regex_matches(&PRODUCT_VERSION_RE, raw, 0, &mut out);
    collect_regex_matches(&VERSION_RE, raw, 0, &mut out);
    collect_regex_matches(&YEAR_RE, raw, 0, &mut out);
    for span in capitalized_spans(raw) {
        push_unique(&mut out, span);
    }

    let retained: Vec<String> = out
        .iter()
        .filter(|candidate| {
            !out.iter()
                .any(|other| other.len() > candidate.len() && other.contains(candidate.as_str()))
        })
        .cloned()
        .collect();
    retained.into_iter().take(MAX_ENTITIES).collect()
}

fn has_code_identifier(entities: &[String], keywords: &[String]) -> bool {
    let code_ext = [
        ".xml", ".java", ".py", ".rs", ".js", ".ts", ".json", ".toml", ".md", ".yml", ".yaml",
        ".gradle", ".html", ".css", ".cpp", ".h", ".go", ".rb", ".sh",
    ];
    entities.iter().any(|e| {
        let l = e.to_lowercase();
        l.starts_with('@')
            || l.contains("++")
            || l.ends_with('#')
            || l.contains('_')
            || code_ext.iter().any(|ext| l.ends_with(ext))
            || l.contains('.')
    }) || keywords
        .iter()
        .any(|k| code_ext.iter().any(|ext| k.ends_with(ext)))
}

fn has_dev_term(keywords: &[String], entities: &[String]) -> bool {
    const DEV_TERMS: &[&str] = &[
        "maven",
        "pom",
        "junit",
        "java",
        "jvm",
        "jdk",
        "gradle",
        "checkstyle",
        "spotbugs",
        "findbugs",
        "pit",
        "mutation",
        "spring",
        "python",
        "rust",
        "cargo",
        "npm",
        "node",
        "docker",
        "kubernetes",
        "git",
        "github",
        "stack",
        "overflow",
        "nullpointerexception",
        "exception",
        "error",
        "annotation",
        "test",
        "compiler",
        "classpath",
        "dependency",
        "dependencies",
        "virtual",
        "threads",
        "xml",
        "api",
        "sdk",
        "sql",
        "react",
        "typescript",
        "javascript",
        "kotlin",
        "scala",
        "cpp",
        "c#",
    ];
    keywords.iter().any(|k| DEV_TERMS.contains(&k.as_str()))
        || entities.iter().any(|e| {
            let l = e.to_lowercase();
            DEV_TERMS
                .iter()
                .any(|t| l == *t || l.starts_with(&format!("{t} ")))
        })
}

fn has_proper_entity(entities: &[String]) -> bool {
    entities.iter().any(|e| {
        if e.is_empty() || has_code_identifier(std::slice::from_ref(e), &[]) {
            return false;
        }
        let words = e.split_whitespace().count();
        let proper_case =
            e.chars().next().is_some_and(char::is_uppercase) && e.chars().any(char::is_lowercase);
        (words >= 2 || proper_case) && !QUESTION_WORDS.contains(&e.to_lowercase().as_str())
    })
}

fn has_paper_hint(raw: &str, keywords: &[String]) -> bool {
    raw.to_lowercase().contains("arxiv")
        || ARXIV_ID_RE.as_ref().is_some_and(|r| r.is_match(raw))
        || keywords.iter().any(|k| {
            matches!(
                k.as_str(),
                "paper" | "preprint" | "research" | "theorem" | "arxiv"
            )
        })
}

fn has_recent_hint(q: &Query) -> bool {
    q.qtype == QuestionType::Recent || is_recent(&q.raw.to_lowercase())
}

fn push_names(out: &mut Vec<&'static str>, names: &[&'static str]) {
    for name in names {
        if !out.contains(name) {
            out.push(name);
        }
    }
}

fn priority_names(q: &Query, keywords: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let code_id = has_code_identifier(&q.entities, keywords);
    let dev = has_dev_term(keywords, &q.entities);
    let proper = has_proper_entity(&q.entities);
    let recent = has_recent_hint(q);
    let paper = has_paper_hint(&q.raw, keywords);

    if code_id {
        push_names(&mut out, &["stackexchange", "github", "docs"]);
    }
    if dev {
        push_names(&mut out, &["stackexchange", "docs", "github"]);
    }
    if paper {
        push_names(&mut out, &["arxiv"]);
    }
    if proper {
        push_names(&mut out, &["wikipedia", "wikidata"]);
    }
    if recent {
        push_names(&mut out, &["hackernews", "github", "docs"]);
    }

    let base: &[&'static str] = match q.qtype {
        QuestionType::Definition => &["wikipedia", "wikidata", "docs", "local"],
        QuestionType::HowTo => &["stackexchange", "docs", "github", "wikipedia", "local"],
        QuestionType::Comparison => &[
            "wikipedia",
            "wikidata",
            "hackernews",
            "stackexchange",
            "local",
        ],
        QuestionType::Why => &["wikipedia", "stackexchange", "docs", "hackernews", "local"],
        QuestionType::Fact => &["wikipedia", "wikidata", "docs", "local"],
        QuestionType::Error => &["stackexchange", "github", "docs", "hackernews", "local"],
        QuestionType::Recent => &["hackernews", "github", "docs", "wikipedia", "local"],
    };
    push_names(&mut out, base);
    out
}

/// Maps a [`Query`] (question type + entity hints) to available source IDs.
///
/// Returns a deduplicated ordered subset of `available`, falling back to the
/// first available source so routing never returns an empty set when sources
/// are available.
pub fn select_sources(q: &Query, available: &[SourceId]) -> Vec<SourceId> {
    if available.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<SourceId> = Vec::new();
    for name in priority_names(q, &q.keywords) {
        if let Some(id) = available.iter().find(|s| s.as_str() == name) {
            if !out.iter().any(|s| s == name) {
                out.push(id.clone());
            }
        }
    }
    if out.is_empty() {
        out.push(available[0].clone());
    }
    out
}

/// Rule-based [`Router`] selecting from all known source adapters.
#[derive(Debug, Default, Clone, Copy)]
pub struct RuleRouter;

impl RuleRouter {
    /// Creates a new rule-based router.
    pub fn new() -> Self {
        Self
    }
}

impl Router for RuleRouter {
    fn select(&self, q: &Query) -> Vec<SourceId> {
        let all: Vec<SourceId> = [
            "wikipedia",
            "stackexchange",
            "github",
            "wikidata",
            "arxiv",
            "hackernews",
            "docs",
            "local",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        select_sources(q, &all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn eval_file(name: &str) -> Vec<String> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../eval")
            .join(name);
        let content = fs::read_to_string(path).unwrap_or_default();
        content
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .map(|l| l.split('\t').next().unwrap_or("").to_owned())
            .collect()
    }

    fn available() -> Vec<SourceId> {
        [
            "wikipedia",
            "stackexchange",
            "github",
            "wikidata",
            "arxiv",
            "hackernews",
            "docs",
            "local",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
    }

    #[test]
    fn offline_eval_classification_parity() {
        let expected = [
            (
                "What file describes a Maven project and its dependencies?",
                QuestionType::Fact,
            ),
            (
                "What is the mutation score in mutation testing?",
                QuestionType::Definition,
            ),
            (
                "Which Java version made virtual threads final?",
                QuestionType::Fact,
            ),
            ("What does Checkstyle check?", QuestionType::Fact),
            ("How do I write a test in JUnit 5?", QuestionType::HowTo),
            (
                "What is the successor of FindBugs?",
                QuestionType::Definition,
            ),
        ];
        let questions = eval_file("questions-offline.tsv");
        assert!(questions.len() >= 6);
        for (question, qtype) in expected {
            assert!(
                questions.contains(&question.to_owned()),
                "missing eval question: {question}"
            );
            assert_eq!(analyze(question).qtype, qtype, "wrong type for: {question}");
        }
    }

    #[test]
    fn wikipedia_eval_classification_parity() {
        let expected = [
            (
                "What is the capital of Australia?",
                QuestionType::Definition,
            ),
            (
                "Who wrote the novel Pride and Prejudice?",
                QuestionType::Fact,
            ),
            (
                "What is the speed of light in a vacuum?",
                QuestionType::Definition,
            ),
            ("When did the Berlin Wall fall?", QuestionType::Fact),
            ("What is mutation testing?", QuestionType::Definition),
            (
                "What is the tallest mountain in the world?",
                QuestionType::Definition,
            ),
            (
                "Who developed the Java programming language?",
                QuestionType::Fact,
            ),
            ("What does JVM stand for?", QuestionType::Fact),
            (
                "Which planet is known as the Red Planet?",
                QuestionType::Fact,
            ),
            ("What is photosynthesis?", QuestionType::Definition),
        ];
        let questions = eval_file("questions-wikipedia.tsv");
        assert_eq!(questions.len(), 10);
        for (question, qtype) in expected {
            assert!(
                questions.contains(&question.to_owned()),
                "missing eval question: {question}"
            );
            assert_eq!(analyze(question).qtype, qtype, "wrong type for: {question}");
        }
    }

    #[test]
    fn java_precedence_and_new_types() {
        assert_eq!(analyze("Rust vs Go").qtype, QuestionType::Comparison);
        assert_eq!(
            analyze("Compare Maven and Gradle").qtype,
            QuestionType::Comparison
        );
        assert_eq!(
            analyze("Difference between JVM and JDK").qtype,
            QuestionType::Comparison
        );
        assert_eq!(analyze("How to install Maven").qtype, QuestionType::HowTo);
        assert_eq!(analyze("How can I fix pom.xml").qtype, QuestionType::Error);
        assert_eq!(
            analyze("How does virtual threads work?").qtype,
            QuestionType::HowTo
        );
        assert_eq!(
            analyze("Why does the sky look blue?").qtype,
            QuestionType::Why
        );
        assert_eq!(
            analyze("Define photosynthesis").qtype,
            QuestionType::Definition
        );
        assert_eq!(
            analyze("What are virtual threads?").qtype,
            QuestionType::Definition
        );
        assert_eq!(
            analyze("What does JVM stand for?").qtype,
            QuestionType::Fact
        );
        assert_eq!(
            analyze("NullPointerException in java.util.List").qtype,
            QuestionType::Error
        );
        assert_eq!(
            analyze("Build fails with a stack trace").qtype,
            QuestionType::Error
        );
        assert_eq!(
            analyze("Cannot resolve symbol @Test").qtype,
            QuestionType::Error
        );
        assert_eq!(
            analyze("What is the latest Java version?").qtype,
            QuestionType::Recent
        );
        assert_eq!(
            analyze("Recent changes in Rust").qtype,
            QuestionType::Recent
        );
        assert_eq!(
            analyze("Current capital of France").qtype,
            QuestionType::Fact
        );
        assert_eq!(analyze("Releases in 2024").qtype, QuestionType::Recent);
    }

    #[test]
    fn search_by_alias_or_acronym() {
        assert_eq!(
            encyclopedia_search(&analyze("What does HTTP stand for?")),
            "http"
        );
        assert_eq!(
            encyclopedia_search(&analyze("Which city is known as the Big Apple?")),
            "\"big apple\""
        );
        assert_eq!(
            encyclopedia_search(&analyze("What is a database?")),
            "database"
        );
    }

    #[test]
    fn keywords_match_ae_text() {
        let q = analyze("What is the capital of Australia?");
        assert_eq!(q.keywords, ae_text::keywords(&q.raw));
        assert_eq!(q.search_query, "capital australia");
        assert_eq!(q.raw, "What is the capital of Australia?");
        let dev = analyze("How do I fix NullPointerException in pom.xml?");
        assert_eq!(dev.keywords, ["fix", "nullpointerexception", "pom.xml"]);
        let cpp = analyze("How do I fix a C++ linker error?");
        assert!(cpp.keywords.iter().any(|k| k == "c++"));
    }

    #[test]
    fn entity_extraction() {
        let q = analyze("How do I fix @Test in pom.xml with java.util.List and C++?");
        assert!(q.entities.iter().any(|e| e == "@Test"));
        assert!(q.entities.iter().any(|e| e == "pom.xml"));
        assert!(q.entities.iter().any(|e| e == "java.util.List"));
        assert!(q.entities.iter().any(|e| e == "C++"));

        let q = analyze("What is the capital of Australia?");
        assert_eq!(q.entities, ["Australia"]);
        let q = analyze("Who wrote the novel Pride and Prejudice?");
        assert_eq!(q.entities, ["Pride and Prejudice"]);
        let q = analyze("When did the Berlin Wall fall?");
        assert_eq!(q.entities, ["Berlin Wall"]);
        let q = analyze("Which Java version was released in 2024?");
        assert!(q.entities.iter().any(|e| e == "2024"));
        assert!(q.entities.iter().any(|e| e == "Java"));
        let q = analyze("How do I write a test in JUnit 5?");
        assert!(q.entities.iter().any(|e| e == "JUnit 5" || e == "JUnit"));
        let q = analyze("What does JVM stand for?");
        assert_eq!(q.entities, ["JVM"]);
        let q = analyze("Mean violet \"quoted phrase\" error");
        assert!(q.entities.iter().any(|e| e == "quoted phrase"));
    }

    #[test]
    fn rewrites_are_deterministic_and_bounded() {
        let q = analyze("What is the capital of Australia?");
        let r = rewrites(&q);
        assert_eq!(q.rewrites, r);
        assert!(r.len() <= 3);
        assert!(r.iter().any(|s| s.contains("capital")));
        assert!(r.iter().any(|s| s == "Australia"));
        assert!(r.iter().any(|s| s == "\"capital of australia\""));

        let q = analyze("How do I write a test in JUnit 5?");
        assert_eq!(rewrites(&q), q.rewrites);
        assert!(q.rewrites.len() <= 3);
        assert!(q.rewrites.iter().any(|s| s.contains("junit")));

        let q = analyze("???");
        assert!(q.rewrites.len() <= 3);
    }

    #[test]
    fn router_and_select_sources() {
        let all = available();
        let router = RuleRouter::new();
        for question in eval_file("questions-offline.tsv")
            .into_iter()
            .chain(eval_file("questions-wikipedia.tsv"))
        {
            let q = analyze(&question);
            let picked = router.select(&q);
            assert!(!picked.is_empty());
            assert!(picked.iter().all(|id| all.contains(id)));
            assert_eq!(picked, select_sources(&q, &all));
        }

        let err = analyze("NullPointerException in pom.xml");
        let picked = select_sources(&err, &all);
        assert_eq!(picked.first().map(|s| s.as_str()), Some("stackexchange"));
        assert!(picked.iter().any(|s| s.as_str() == "github"));

        let fact = analyze("What is the capital of Australia?");
        let picked = select_sources(&fact, &all);
        assert_eq!(picked.first().map(|s| s.as_str()), Some("wikipedia"));
        assert!(picked.iter().any(|s| s.as_str() == "wikidata"));

        let paper = analyze("What is the arxiv paper 2301.00001 about?");
        assert!(select_sources(&paper, &all)
            .iter()
            .any(|s| s.as_str() == "arxiv"));

        assert_eq!(select_sources(&err, &[]), Vec::<SourceId>::new());
        let limited = [SourceId::from("local")];
        assert_eq!(select_sources(&err, &limited), limited);
    }
}
