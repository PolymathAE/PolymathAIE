#![forbid(unsafe_code)]
//! HTML cleaning and passage splitting.
//!
//! This crate ports the Java prototype `PassageSplitter` behavior and provides
//! HTML-to-text extraction that preserves structural boundaries for splitting.

use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{Html, Selector};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

/// Opaque identifier for a source adapter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SourceId(pub String);

impl SourceId {
    /// Creates a new source identifier.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Opaque identifier for a passage.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PassageId(pub String);

impl PassageId {
    /// Creates a new passage identifier.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// The kind of content a passage contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassageKind {
    /// Normal prose text.
    Prose,
    /// Source code or preformatted block.
    Code,
    /// Tabular content.
    Table,
    /// List content.
    List,
}

/// A document to be split into passages.
#[derive(Debug, Clone)]
pub struct Document {
    /// Document title.
    pub title: String,
    /// Canonical URL.
    pub url: url::Url,
    /// Raw or cleaned text content.
    pub text: String,
    /// Source that produced the document.
    pub source: SourceId,
}

/// A ranked/splittable passage unit.
#[derive(Debug, Clone)]
pub struct Passage {
    /// Stable passage identifier.
    pub id: PassageId,
    /// Title of the source document.
    pub doc_title: String,
    /// URL of the source document.
    pub url: url::Url,
    /// Passage text.
    pub text: String,
    /// Source that produced the passage.
    pub source: SourceId,
    /// Zero-based index within the document.
    pub index: u32,
    /// Kind of passage.
    pub kind: PassageKind,
    /// Nearest section heading, if any.
    pub heading: Option<String>,
    /// Multiplicative prior used by ranking.
    pub prior: f32,
}

impl Passage {
    /// Text used for scoring: title is included so title terms boost passages.
    pub fn scoring_text(&self) -> String {
        let mut out = String::with_capacity(self.doc_title.len() + 1 + self.text.len());
        out.push_str(&self.doc_title);
        out.push(' ');
        out.push_str(&self.text);
        out
    }
}

/// Trait for splitting documents into passages.
pub trait Splitter: Send + Sync {
    /// Splits a document into passages.
    fn split(&self, d: &Document) -> Vec<Passage>;
}

static NEXT_PASSAGE_ID: AtomicU64 = AtomicU64::new(1);

fn next_passage_id() -> PassageId {
    let n = NEXT_PASSAGE_ID.fetch_add(1, Ordering::Relaxed);
    PassageId(format!("p{n}"))
}

static WHITESPACE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").expect("valid regex"));
static SENTENCE_SPLIT_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?P<end>[.!?])\s+").expect("valid regex"));

/// Minimum passage length for normal flushes.
pub const MIN_PASSAGE_CHARS: usize = 150;
/// Maximum passage length target.
pub const MAX_PASSAGE_CHARS: usize = 900;
/// Minimum length for heading/final flush boundaries.
pub const MIN_BOUNDARY_CHARS: usize = 40;

/// Java `PassageSplitter` parity splitter.
///
/// Rules:
/// - split on blank-line-separated blocks (`\n+`)
/// - strip lines and skip empty lines
/// - lines starting with `==` are heading boundaries: flush with min length 40 and record heading
/// - split long paragraphs on sentence boundaries (`(?<=[.!?])\s+`)
/// - flush when `buffer + chunk + 1 > MAX` or when `buffer >= MIN` after appending
/// - final flush with min length 40
/// - indices increment from 0
pub struct TextSplitter;

impl Default for TextSplitter {
    fn default() -> Self {
        Self
    }
}

impl TextSplitter {
    /// Creates a new splitter.
    pub fn new() -> Self {
        Self
    }
}

impl Splitter for TextSplitter {
    fn split(&self, d: &Document) -> Vec<Passage> {
        split_text(d)
    }
}

fn normalize_space(s: &str) -> String {
    WHITESPACE_RE.replace_all(s.trim(), " ").to_string()
}

fn is_heading_line(line: &str) -> bool {
    line.starts_with("==")
}

fn parse_heading(line: &str) -> String {
    let trimmed = line.trim();
    let stripped = trimmed.trim_start_matches('=').trim_end_matches('=').trim();
    if stripped.is_empty() {
        trimmed.to_string()
    } else {
        stripped.to_string()
    }
}

fn sentence_chunks(para: &str) -> Vec<String> {
    if para.chars().count() <= MAX_PASSAGE_CHARS {
        return vec![para.to_string()];
    }
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    // Split on whitespace after sentence-ending punctuation while keeping punctuation.
    let mut last = 0usize;
    for m in SENTENCE_SPLIT_RE.find_iter(para) {
        // include the punctuation char, exclude trailing spaces
        let end = m.start() + 1;
        let sentence = para[last..end].trim();
        if !sentence.is_empty() {
            push_sentence_chunk(sentence, &mut cur, &mut out);
        }
        last = m.end();
    }
    let tail = para[last..].trim();
    if !tail.is_empty() {
        push_sentence_chunk(tail, &mut cur, &mut out);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.is_empty() {
        vec![para.to_string()]
    } else {
        out
    }
}

fn push_sentence_chunk(sentence: &str, cur: &mut String, out: &mut Vec<String>) {
    let sentence_len = sentence.chars().count();
    let cur_len = cur.chars().count();
    if !cur.is_empty() && cur_len + 1 + sentence_len > MAX_PASSAGE_CHARS {
        out.push(std::mem::take(cur));
    }
    if !cur.is_empty() {
        cur.push(' ');
    }
    cur.push_str(sentence);
}

fn flush(
    buf: &mut String,
    d: &Document,
    out: &mut Vec<Passage>,
    min_len: usize,
    heading: &Option<String>,
) {
    let text = buf.trim().to_string();
    let char_len = text.chars().count();
    if char_len >= min_len && !text.is_empty() {
        let index = out.len() as u32;
        out.push(Passage {
            id: next_passage_id(),
            doc_title: d.title.clone(),
            url: d.url.clone(),
            text,
            source: d.source.clone(),
            index,
            kind: PassageKind::Prose,
            heading: heading.clone(),
            prior: 1.0,
        });
    }
    buf.clear();
}

/// Splits plain text into passages using Java `PassageSplitter` parity rules.
fn split_text(d: &Document) -> Vec<Passage> {
    let mut out: Vec<Passage> = Vec::new();
    let mut buf = String::new();
    let mut current_heading: Option<String> = None;

    for line in d.text.split('\n') {
        let para = line.trim();
        if para.is_empty() {
            continue;
        }
        if is_heading_line(para) {
            flush(&mut buf, d, &mut out, MIN_BOUNDARY_CHARS, &current_heading);
            current_heading = Some(parse_heading(para));
            continue;
        }

        for chunk in sentence_chunks(para) {
            let chunk = chunk.trim();
            if chunk.is_empty() {
                continue;
            }
            let buf_len = buf.chars().count();
            let chunk_len = chunk.chars().count();
            if !buf.is_empty() && buf_len + 1 + chunk_len > MAX_PASSAGE_CHARS {
                flush(&mut buf, d, &mut out, 1, &current_heading);
            }
            if !buf.is_empty() {
                buf.push(' ');
            }
            buf.push_str(chunk);
            if buf.chars().count() >= MIN_PASSAGE_CHARS {
                flush(&mut buf, d, &mut out, 1, &current_heading);
            }
        }
    }

    flush(&mut buf, d, &mut out, MIN_BOUNDARY_CHARS, &current_heading);
    out
}

/// Converts HTML into cleaned text suitable for [`TextSplitter`].
///
/// Behavior:
/// - removes `script`, `style`, `nav`, `footer`, `header`
/// - preserves `<pre>` and `<code>` blocks as lines (marked as code fences)
/// - preserves `<table>` rows as tab-separated lines
/// - preserves `<li>` items as bullet lines
/// - emits heading markers as `== Heading ==` so the splitter sees boundaries
/// - collapses whitespace in normal text
pub fn html_to_text(html: &str) -> String {
    let doc = Html::parse_document(html);
    let remove_sel = Selector::parse("script,style,nav,footer,header,noscript,svg").ok();
    // We'll walk by selecting body-like root; scraper doesn't mutate, so we filter by ancestor.
    let mut out: Vec<String> = Vec::new();

    // Prefer body, fall back to document root.
    let root_sel = Selector::parse("body").ok();
    let body_present = root_sel
        .as_ref()
        .map(|s| doc.select(s).next().is_some())
        .unwrap_or(false);

    let block_sel = Selector::parse(
        "h1,h2,h3,h4,h5,h6,p,pre,code,table,li,blockquote,dt,dd,section,article,main,div",
    )
    .expect("valid selector");

    let mut seen_text = std::collections::HashSet::<String>::new();

    for el in doc.select(&block_sel) {
        if body_present && !has_ancestor_named(&el, "body") && el.value().name() != "body" {
            continue;
        }
        if has_ignored_ancestor(&el, remove_sel.as_ref()) {
            continue;
        }
        // Avoid duplicating nested blocks by only emitting for "leafiest" matching blocks
        // when they contain direct meaningful text or are special elements.
        let name = el.value().name();
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let text = collect_inline_text(&el);
                let text = normalize_space(&text);
                if !text.is_empty() {
                    out.push(format!("== {} ==", text));
                }
            }
            "pre" => {
                let text = collect_code_text(&el);
                let trimmed = text.trim_matches('\n').to_string();
                if !trimmed.trim().is_empty() {
                    out.push("```".to_string());
                    for line in trimmed.lines() {
                        out.push(line.trim_end().to_string());
                    }
                    out.push("```".to_string());
                }
            }
            "code" => {
                // Skip code inside pre (handled above) to avoid duplication.
                if has_ancestor_named(&el, "pre") {
                    continue;
                }
                let text = normalize_space(&collect_code_text(&el));
                if !text.is_empty() {
                    out.push(format!("`{}`", text));
                }
            }
            "table" => {
                if has_ancestor_named(&el, "table") {
                    continue;
                }
                let rows = extract_table_rows(&el);
                for row in rows {
                    let line = row.join("\t");
                    let norm = normalize_space(&line);
                    if !norm.is_empty() {
                        out.push(norm);
                    }
                }
            }
            "li" => {
                // Only emit leaf li text (avoid double when li contains p etc.)
                if element_has_child_selector(&el, "p,pre,table,ul,ol,div") {
                    continue;
                }
                let text = normalize_space(&collect_inline_text(&el));
                if !text.is_empty() {
                    out.push(format!("- {}", text));
                }
            }
            "p" | "blockquote" | "dt" | "dd" => {
                if has_ancestor_named(&el, "li")
                    || has_ancestor_named(&el, "pre")
                    || has_ancestor_named(&el, "table")
                {
                    continue;
                }
                let text = normalize_space(&collect_inline_text(&el));
                if text.is_empty() {
                    continue;
                }
                // de-dup identical consecutive/seen blocks from nested div/p selection
                if seen_text.insert(text.clone()) {
                    out.push(text);
                }
            }
            _ => {
                // For container div/section/article/main, only emit if it has direct text not covered by children.
                if has_ancestor_named(&el, "p")
                    || has_ancestor_named(&el, "li")
                    || has_ancestor_named(&el, "pre")
                    || has_ancestor_named(&el, "table")
                    || has_ancestor_named(&el, "blockquote")
                {
                    continue;
                }
                if element_has_child_selector(
                    &el,
                    "p,pre,table,ul,ol,li,h1,h2,h3,h4,h5,h6,blockquote",
                ) {
                    continue;
                }
                let text = normalize_space(&collect_inline_text(&el));
                if !text.is_empty() && seen_text.insert(text.clone()) {
                    out.push(text);
                }
            }
        }
    }

    // Fallback: if we extracted nothing (e.g. plain fragment), use full document text.
    if out.is_empty() {
        let text = normalize_space(&doc.root_element().text().collect::<Vec<_>>().join(" "));
        if !text.is_empty() {
            return text;
        }
    }

    // Collapse consecutive duplicate lines and join.
    let mut cleaned: Vec<String> = Vec::new();
    for line in out {
        let is_marker = line.starts_with("== ") || line == "```";
        if !is_marker {
            if let Some(last) = cleaned.last() {
                if last == &line {
                    continue;
                }
            }
        }
        cleaned.push(line);
    }
    cleaned.join("\n")
}


fn has_ignored_ancestor(el: &scraper::ElementRef<'_>, _remove_sel: Option<&Selector>) -> bool {
    for anc in el.ancestors() {
        if let Some(ael) = scraper::ElementRef::wrap(anc) {
            let name = ael.value().name();
            if matches!(
                name,
                "script" | "style" | "nav" | "footer" | "header" | "noscript" | "svg"
            ) {
                return true;
            }
        }
    }
    false
}

fn has_ancestor_named(el: &scraper::ElementRef<'_>, name: &str) -> bool {
    el.ancestors().skip(1).any(|n| {
        scraper::ElementRef::wrap(n)
            .map(|a| a.value().name() == name)
            .unwrap_or(false)
    })
}

fn element_has_child_selector(el: &scraper::ElementRef<'_>, selector_str: &str) -> bool {
    let Ok(sel) = Selector::parse(selector_str) else {
        return false;
    };
    el.select(&sel).next().is_some()
}

fn collect_inline_text(el: &scraper::ElementRef<'_>) -> String {
    let mut s = String::new();
    for t in el.text() {
        s.push_str(t);
        s.push(' ');
    }
    s
}

fn collect_code_text(el: &scraper::ElementRef<'_>) -> String {
    let mut s = String::new();
    for t in el.text() {
        s.push_str(t);
    }
    s
}

fn extract_table_rows(table: &scraper::ElementRef<'_>) -> Vec<Vec<String>> {
    let row_sel = Selector::parse("tr").expect("valid selector");
    let cell_sel = Selector::parse("th,td").expect("valid selector");
    let mut rows = Vec::new();
    for row in table.select(&row_sel) {
        let mut cells = Vec::new();
        for cell in row.select(&cell_sel) {
            let text = normalize_space(&collect_inline_text(&cell));
            if !text.is_empty() {
                cells.push(text);
            }
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    rows
}

/// Builds a [`Document`] from HTML by converting it to cleaned text.
///
/// This is a convenience for callers that have raw HTML and want a `Document`
/// ready for [`TextSplitter`].
pub fn html_document(title: &str, url: url::Url, source: SourceId, html: &str) -> Document {
    Document {
        title: title.to_string(),
        url,
        text: html_to_text(html),
        source,
    }
}

/// Splits an HTML document into passages.
///
/// Equivalent to `html_document` followed by [`TextSplitter::split`].
pub fn split_html(title: &str, url: url::Url, source: SourceId, html: &str) -> Vec<Passage> {
    let doc = html_document(title, url, source, html);
    TextSplitter::new().split(&doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn fixture(name: &str) -> String {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let path = base.join("../../eval/corpus").join(name);
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    fn doc_from_fixture(name: &str, title: &str) -> Document {
        Document {
            title: title.to_string(),
            url: url::Url::parse("https://example.com/test").expect("url"),
            text: fixture(name),
            source: SourceId::new("test"),
        }
    }

    #[test]
    fn junit_contains_test_annotation() {
        let passages = TextSplitter::new().split(&doc_from_fixture("junit.txt", "JUnit"));
        assert!(passages.iter().any(|p| p.text.contains("@Test")));
    }

    #[test]
    fn maven_contains_pom_xml() {
        let passages = TextSplitter::new().split(&doc_from_fixture("maven.txt", "Apache Maven"));
        assert!(passages
            .iter()
            .any(|p| p.text.to_lowercase().contains("pom.xml")));
    }

    #[test]
    fn splitter_bounds_and_indices() {
        let names = [
            "junit.txt",
            "maven.txt",
            "pit.txt",
            "spotbugs.txt",
            "virtualthreads.txt",
        ];
        for name in names {
            let title = name.trim_end_matches(".txt");
            let passages = TextSplitter::new().split(&doc_from_fixture(name, title));
            for (i, p) in passages.iter().enumerate() {
                assert_eq!(p.index as usize, i, "{name} index mismatch");
                assert!(!p.text.trim().is_empty(), "{name} empty passage");
                assert_eq!(p.prior, 1.0);
                assert_eq!(p.kind, PassageKind::Prose);
                assert_eq!(p.doc_title, title);
                // Allow single oversized sentence/chunk as in Java behavior.
                let char_len = p.text.chars().count();
                if char_len > MAX_PASSAGE_CHARS {
                    // must be a single chunk that could not be split further
                    let chunks = sentence_chunks(&p.text);
                    assert!(
                        chunks.len() <= 1,
                        "{name} oversized passage should be unsplittable: {char_len}"
                    );
                }
            }
        }
    }

    #[test]
    fn heading_sets_boundary_and_metadata() {
        let doc = Document {
            title: "Doc".to_string(),
            url: url::Url::parse("https://example.com").expect("url"),
            text: "Intro text that is long enough to be its own passage when flushed by a heading boundary. It keeps going a bit.\n== Section ==\nThis is section body text that should be long enough to form a passage on its own for the test.".to_string(),
            source: SourceId::new("test"),
        };
        let passages = TextSplitter::new().split(&doc);
        assert!(passages.len() >= 2);
        assert!(passages[0].heading.is_none());
        assert_eq!(passages[1].heading.as_deref(), Some("Section"));
    }

    #[test]
    fn html_to_text_extracts_structure() {
        let html = r#"
        <html><head><style>body{}</style></head>
        <body>
          <nav>ignore me</nav>
          <h1>Title</h1>
          <p>Hello <b>world</b>. This is a paragraph.</p>
          <pre><code>fn main() {}</code></pre>
          <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>
          <ul><li>First item</li><li>Second item</li></ul>
          <footer>copyright</footer>
        </body></html>"#;
        let text = html_to_text(html);
        assert!(text.contains("== Title =="));
        assert!(text.contains("Hello world"));
        assert!(text.contains("fn main() {}"));
        assert!(text.contains("A\tB") || (text.contains("A") && text.contains("B")));
        assert!(text.contains("- First item"));
        assert!(!text.to_lowercase().contains("ignore me"));
        assert!(!text.to_lowercase().contains("copyright"));
    }

    #[test]
    fn split_html_produces_passages() {
        let html = "<html><body><h1>JUnit</h1><p>JUnit is a unit testing framework for the Java programming language. Tests are methods annotated with @Test.</p></body></html>";
        let passages = split_html(
            "JUnit",
            url::Url::parse("https://example.com/junit").expect("url"),
            SourceId::new("wiki"),
            html,
        );
        assert!(!passages.is_empty());
        assert!(passages.iter().any(|p| p.text.contains("@Test")));
        assert!(passages
            .iter()
            .all(|p| p.url.as_str().contains("example.com")));
    }
}
