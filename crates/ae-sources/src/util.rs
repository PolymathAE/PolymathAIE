use ae_types::SourceError;

/// Builds a [`SourceError`] for an invalid URL.
pub fn url_error(context: &str, err: impl std::fmt::Display) -> SourceError {
    SourceError::Other(format!("{context}: {err}"))
}

/// Builds a [`SourceError`] for parse/format issues.
pub fn parse_error(context: &str, err: impl std::fmt::Display) -> SourceError {
    SourceError::Other(format!("{context}: {err}"))
}

/// Strips simple HTML tags and converts basic structure to plain text.
/// Preserves `<pre>`/`<code>` blocks as fenced code blocks.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    let bytes = html.as_bytes();
    let mut in_pre = false;
    let mut in_code = false;
    let mut tag_buf = String::new();
    let mut in_tag = false;
    let mut pending_newline = false;

    while i < bytes.len() {
        let ch = html[i..].chars().next().unwrap_or('\0');
        let ch_len = ch.len_utf8();
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let tag = tag_buf.trim().to_ascii_lowercase();
                let tag_name = tag
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                let is_close = tag.starts_with('/');
                match tag_name {
                    "pre" => {
                        if is_close {
                            if in_pre {
                                out.push_str("\n```\n");
                                in_pre = false;
                            }
                        } else {
                            if !in_pre {
                                out.push_str("\n```\n");
                                in_pre = true;
                            }
                        }
                    }
                    "code" => {
                        if is_close {
                            if in_code && !in_pre {
                                out.push('`');
                            }
                            in_code = false;
                        } else {
                            in_code = true;
                            if !in_pre {
                                out.push('`');
                            }
                        }
                    }
                    "br" | "br/" => out.push('\n'),
                    "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                    | "section" | "article" => {
                        out.push('\n');
                    }
                    _ => {}
                }
                tag_buf.clear();
            } else {
                tag_buf.push(ch);
            }
            i += ch_len;
            continue;
        }

        if ch == '<' {
            in_tag = true;
            tag_buf.clear();
            i += ch_len;
            continue;
        }

        if in_pre {
            out.push(ch);
            i += ch_len;
            continue;
        }

        match ch {
            '&' => {
                // decode a few common entities
                let rest = &html[i..];
                if rest.starts_with("&amp;") {
                    out.push('&');
                    i += 5;
                    continue;
                }
                if rest.starts_with("&lt;") {
                    out.push('<');
                    i += 4;
                    continue;
                }
                if rest.starts_with("&gt;") {
                    out.push('>');
                    i += 4;
                    continue;
                }
                if rest.starts_with("&quot;") {
                    out.push('"');
                    i += 6;
                    continue;
                }
                if rest.starts_with("&#39;") {
                    out.push('\'');
                    i += 5;
                    continue;
                }
                if rest.starts_with("&nbsp;") {
                    out.push(' ');
                    i += 6;
                    continue;
                }
                out.push('&');
                i += ch_len;
            }
            '\n' | '\r' | '\t' | ' ' => {
                if !pending_newline {
                    out.push(' ');
                    pending_newline = true;
                }
                i += ch_len;
            }
            _ => {
                pending_newline = false;
                out.push(ch);
                i += ch_len;
            }
        }
    }

    // collapse blank lines and trim
    let mut cleaned = String::with_capacity(out.len());
    let mut blank = 0usize;
    for line in out.lines() {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            blank += 1;
            if blank <= 1 {
                cleaned.push('\n');
            }
        } else {
            blank = 0;
            cleaned.push_str(trimmed.trim());
            cleaned.push('\n');
        }
    }
    cleaned.trim().to_string()
}

/// Minimal percent-encoding for URL path segments (spaces handled by caller when needed).
pub fn encode_component(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
