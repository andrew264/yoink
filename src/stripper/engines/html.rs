use super::{c_like, jsx_tsx};
use crate::stripper::{PROTECTED, REMOVED};

pub fn scan(source: &[u8], marks: &mut [u8]) {
    let mut i = 0;
    while i < source.len() {
        if source[i..].starts_with(b"<!--") {
            let start = i;
            i += 4;
            while i < source.len() && !source[i..].starts_with(b"-->") {
                i += 1;
            }
            i = (i + 3).min(source.len());
            marks[start..i].fill(REMOVED);
        } else if source[i] == b'<' {
            let start = i;
            i += 1;
            while i < source.len() && source[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let name = &source[start + 1..i];
            let attributes_start = i;
            while i < source.len() {
                if matches!(source[i], b'\'' | b'"') {
                    let quote = source[i];
                    let begin = i;
                    i += 1;
                    while i < source.len() && source[i] != quote {
                        i += 1;
                    }
                    i = (i + 1).min(source.len());
                    marks[begin..i].fill(PROTECTED);
                } else if source[i] == b'>' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            let script = name.eq_ignore_ascii_case(b"script");
            let style = name.eq_ignore_ascii_case(b"style");
            let verbatim =
                name.eq_ignore_ascii_case(b"pre") || name.eq_ignore_ascii_case(b"textarea");
            if script || style || verbatim {
                let begin = i;
                // HTML raw-text closing tags terminate even inside JS/CSS strings.
                while i < source.len() {
                    if source[i..].starts_with(b"</")
                        && source
                            .get(i + 2..i + 2 + name.len())
                            .is_some_and(|s| s.eq_ignore_ascii_case(name))
                        && source
                            .get(i + 2 + name.len())
                            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
                    {
                        break;
                    }
                    i += 1;
                }
                if style {
                    c_like::scan(
                        &source[begin..i],
                        &mut marks[begin..i],
                        c_like::SyntaxConfig::CSS,
                    );
                } else if script && executable_script(&source[attributes_start..begin]) {
                    jsx_tsx::scan(&source[begin..i], &mut marks[begin..i], false);
                } else {
                    marks[begin..i].fill(PROTECTED);
                }
            }
        } else {
            i += 1;
        }
    }
}

fn executable_script(attributes: &[u8]) -> bool {
    // Parse attributes rather than matching substrings inside quoted values.
    let mut i = 0;
    while i < attributes.len() {
        while i < attributes.len() && !attributes[i].is_ascii_alphanumeric() {
            i += 1;
        }
        let start = i;
        while i < attributes.len()
            && (attributes[i].is_ascii_alphanumeric() || matches!(attributes[i], b'-' | b'_'))
        {
            i += 1;
        }
        let name = &attributes[start..i];
        while i < attributes.len() && attributes[i].is_ascii_whitespace() {
            i += 1;
        }
        if attributes.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while i < attributes.len() && attributes[i].is_ascii_whitespace() {
            i += 1;
        }
        let quote = attributes
            .get(i)
            .copied()
            .filter(|b| matches!(b, b'\'' | b'"'));
        if quote.is_some() {
            i += 1;
        }
        let start = i;
        while i < attributes.len()
            && if let Some(q) = quote {
                attributes[i] != q
            } else {
                !attributes[i].is_ascii_whitespace() && attributes[i] != b'>'
            }
        {
            i += 1;
        }
        let value = &attributes[start..i];
        if quote.is_some() {
            i = (i + 1).min(attributes.len());
        }
        if name.eq_ignore_ascii_case(b"type") {
            return value.is_empty()
                || [
                    b"module".as_slice(),
                    b"text/javascript",
                    b"application/javascript",
                    b"text/ecmascript",
                    b"application/ecmascript",
                ]
                .iter()
                .any(|kind| value.eq_ignore_ascii_case(kind));
        }
    }
    true
}
