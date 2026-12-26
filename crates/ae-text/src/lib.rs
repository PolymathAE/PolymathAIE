#![forbid(unsafe_code)]
//! Shared tokenizer, stop-word set, and light stemmer.
//!
//! Ports `dev.answerengine.Text` from the Java prototype so that query analysis
//! and BM25 ranking share a single source of truth.

use once_cell::sync::Lazy;
use std::collections::HashSet;

/// Stop words removed by [`keywords`], identical to Java's `Text.STOP`.
pub static STOP: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    HashSet::from([
        "a", "an", "the", "is", "are", "was", "were", "be", "been", "am", "do", "does", "did",
        "of", "to", "in", "on", "at", "for", "from", "by", "with", "and", "or", "but", "not", "no",
        "it", "its", "this", "that", "these", "those", "what", "which", "who", "whom", "whose",
        "when", "where", "why", "how", "can", "could", "should", "would", "will", "shall", "may",
        "might", "i", "you", "he", "she", "we", "they", "me", "my", "your", "our", "their", "as",
        "so", "if", "than", "then", "there", "about", "into", "over", "between", "vs", "versus",
        "use", "using",
    ])
});

/// Word pattern applied to lowercased input, matching Java's `Text.WORD`
/// and keeping trailing `+`/`#` so `c++` and `c#` stay intact.
pub const WORD: &str = r"[a-z0-9]+(?:[.#+][a-z0-9]+)*[+#]*";

fn is_digit_or_lower(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

fn is_separator(b: u8) -> bool {
    b == b'.' || b == b'#' || b == b'+'
}

fn is_trailing_marker(b: u8) -> bool {
    b == b'#' || b == b'+'
}

/// Lowercased words matching [`WORD`] with stop words removed.
///
/// Code-like tokens such as `pom.xml`, `C++`, `C#`, `java.util.List`, and
/// `NullPointerException` are preserved intact.
pub fn keywords(s: &str) -> Vec<String> {
    let lower = s.to_lowercase();
    let bytes = lower.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < len {
        let at_prefix = bytes[i] == b'@'
            && i + 1 < len
            && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_');
        if !is_digit_or_lower(bytes[i]) && !at_prefix {
            i += 1;
            continue;
        }
        let start = i;
        if at_prefix {
            i += 1;
        }
        while i < len && is_digit_or_lower(bytes[i]) {
            i += 1;
        }
        loop {
            if i + 1 < len && is_separator(bytes[i]) && is_digit_or_lower(bytes[i + 1]) {
                i += 1;
                while i < len && is_digit_or_lower(bytes[i]) {
                    i += 1;
                }
            } else {
                break;
            }
        }
        while i < len && is_trailing_marker(bytes[i]) {
            i += 1;
        }
        let word = &lower[start..i];
        if !STOP.contains(word) {
            out.push(word.to_owned());
        }
    }
    out
}

/// [`keywords`] with each word passed through the light [`stem`]mer.
pub fn tokens(s: &str) -> Vec<String> {
    keywords(s).iter().map(|k| stem(k)).collect()
}

/// Light stemmer ported from Java's `Text.stem`.
///
/// Applies, in order: `ies` -> `y` (len > 4), `ing` -> `""` (len > 5),
/// `ed` -> `""` (len > 4), trailing `s` -> `""` (len > 3, not `ss`).
pub fn stem(w: &str) -> String {
    let len = w.chars().count();
    let strip = |suffix_len: usize| w[..w.len() - suffix_len].to_owned();
    if len > 4 && w.ends_with("ies") {
        return format!("{}y", strip(3));
    }
    if len > 5 && w.ends_with("ing") {
        return strip(3);
    }
    if len > 4 && w.ends_with("ed") {
        return strip(2);
    }
    if len > 3 && w.ends_with('s') && !w.ends_with("ss") {
        return strip(1);
    }
    w.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_set_matches_java() {
        assert_eq!(STOP.len(), 75);
        for w in [
            "a", "an", "the", "is", "are", "was", "were", "be", "been", "am", "do", "does", "did",
            "of", "to", "in", "on", "at", "for", "from", "by", "with", "and", "or", "but", "not",
            "no", "it", "its", "this", "that", "these", "those", "what", "which", "who", "whom",
            "whose", "when", "where", "why", "how", "can", "could", "should", "would", "will",
            "shall", "may", "might", "i", "you", "he", "she", "we", "they", "me", "my", "your",
            "our", "their", "as", "so", "if", "than", "then", "there", "about", "into", "over",
            "between", "vs", "versus", "use", "using",
        ] {
            assert!(STOP.contains(w), "missing stop word: {w}");
        }
        assert!(!STOP.contains("java"));
        assert!(!STOP.contains("mutation"));
    }

    #[test]
    fn preserves_code_tokens() {
        assert_eq!(keywords("pom.xml"), ["pom.xml"]);
        assert_eq!(keywords("C++"), ["c++"]);
        assert_eq!(keywords("java.util.List"), ["java.util.list"]);
        assert_eq!(keywords("NullPointerException"), ["nullpointerexception"]);
        assert_eq!(keywords("@Test"), ["@test"]);
        assert_eq!(keywords("C# vs F#"), ["c#", "f#"]);
        assert_eq!(
            keywords("How do I fix @Test in pom.xml with java.util.List and C++?"),
            ["fix", "@test", "pom.xml", "java.util.list", "c++"]
        );
    }

    #[test]
    fn removes_stop_words_and_lowercases() {
        assert_eq!(
            keywords("What is the capital of Australia?"),
            ["capital", "australia"]
        );
        assert_eq!(keywords("The vs versus between"), Vec::<String>::new());
        assert_eq!(keywords(""), Vec::<String>::new());
        assert_eq!(keywords("!!! ???"), Vec::<String>::new());
        assert_eq!(keywords("z.# +b"), ["z", "b"]);
    }

    #[test]
    fn stemmer_parity() {
        assert_eq!(stem("tries"), "try");
        assert_eq!(stem("stories"), "story");
        assert_eq!(stem("running"), "runn");
        assert_eq!(stem("testing"), "test");
        assert_eq!(stem("coded"), "cod");
        assert_eq!(stem("bugfix"), "bugfix");
        assert_eq!(stem("boxes"), "boxe");
        assert_eq!(stem("bugs"), "bug");
        assert_eq!(stem("class"), "class");
        assert_eq!(stem("ies"), "ies");
        assert_eq!(stem("ing"), "ing");
        assert_eq!(stem("ed"), "ed");
        assert_eq!(stem("bus"), "bus");
        assert_eq!(stem("s"), "s");
        assert_eq!(stem("résumés"), "résumé");
    }

    #[test]
    fn tokenizes_parity_examples() {
        assert_eq!(
            tokens("What is the mutation score in mutation testing?"),
            ["mutation", "score", "mutation", "test"]
        );
        assert_eq!(
            tokens("How do I write a test in JUnit 5?"),
            ["write", "test", "junit", "5"]
        );
        assert_eq!(
            tokens("Which Java version made virtual threads final?"),
            ["java", "version", "made", "virtual", "thread", "final"]
        );
    }
}
