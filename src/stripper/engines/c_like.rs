use super::super::{PROTECTED, block_comment, line_comment, quoted};

pub struct SyntaxConfig {
    pub line_comments: bool,
    pub block_comments: bool,
    pub quotes: &'static [u8],
    pub triple_quotes: bool,
    pub css_urls: bool,
}

impl SyntaxConfig {
    pub const CSS: Self = Self {
        line_comments: false,
        block_comments: true,
        quotes: b"\"'",
        triple_quotes: false,
        css_urls: true,
    };
    pub const PRISMA: Self = Self {
        line_comments: true,
        block_comments: true,
        quotes: b"\"",
        triple_quotes: false,
        css_urls: false,
    };
    pub const JAVA: Self = Self {
        line_comments: true,
        block_comments: true,
        quotes: b"\"'",
        triple_quotes: true,
        css_urls: false,
    };
}

pub fn scan(source: &[u8], marks: &mut [u8], config: SyntaxConfig) {
    let mut i = 0;
    while i < source.len() {
        if config.triple_quotes && source[i..].starts_with(b"\"\"\"") {
            let start = i;
            i += 3;
            while i < source.len() {
                if source[i] == b'\\' {
                    i = (i + 2).min(source.len());
                } else if source[i..].starts_with(b"\"\"\"") {
                    i += 3;
                    break;
                } else {
                    i += 1;
                }
            }
            marks[start..i].fill(PROTECTED);
        } else if config.quotes.contains(&source[i]) {
            i = quoted(source, marks, i);
        } else if config.css_urls
            && source[i..]
                .get(..4)
                .is_some_and(|s| s.eq_ignore_ascii_case(b"url("))
            && (i == 0
                || !(source[i - 1].is_ascii_alphanumeric() || matches!(source[i - 1], b'_' | b'-')))
        {
            let start = i;
            i += 4;
            while i < source.len() {
                match source[i] {
                    b'\'' | b'"' => i = quoted(source, marks, i),
                    b'\\' => i = (i + 2).min(source.len()),
                    b')' => {
                        i += 1;
                        break;
                    }
                    _ => i += 1,
                }
            }
            marks[start..i].fill(PROTECTED);
        } else if config.line_comments && source[i..].starts_with(b"//") {
            i = line_comment(source, marks, i);
        } else if config.block_comments && source[i..].starts_with(b"/*") {
            i = block_comment(source, marks, i);
        } else if source[i] == b'\\' && config.css_urls {
            // Escaped quotes and slashes in CSS identifiers are not delimiters.
            i = (i + 2).min(source.len());
        } else {
            i += 1;
        }
    }
}
