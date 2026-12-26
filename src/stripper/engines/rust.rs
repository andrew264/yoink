use super::super::{PROTECTED, line_comment, nested_block_comment, quoted};

pub fn scan(source: &[u8], marks: &mut [u8]) {
    let mut i = 0;
    while i < source.len() {
        if i == 0 && source[i..].starts_with(b"#!") {
            // Preserve Rust inner attributes (`#![allow(...)]`), only strip Unix shebangs.
            if !source[i..].starts_with(b"#![") {
                i = line_comment(source, marks, i);
                continue;
            }
        }

        if source[i..].starts_with(b"//") {
            i = line_comment(source, marks, i);
            continue;
        }

        if source[i..].starts_with(b"/*") {
            i = nested_block_comment(source, marks, i);
            continue;
        }

        if let Some(end) = try_raw_string(source, marks, i) {
            i = end;
            continue;
        }

        match source[i] {
            b'"' => i = quoted(source, marks, i),
            b'\'' => {
                if let Some(end) = try_char_literal(source, marks, i) {
                    i = end;
                } else {
                    // Lifetime or loop label (e.g. `'a`, `'static`, `'outer:`).
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn try_raw_string(source: &[u8], marks: &mut [u8], start: usize) -> Option<usize> {
    if start > 0 && is_ident_continue(source[start - 1]) {
        return None;
    }

    let prefix_len = if source[start] == b'r' {
        1
    } else if source[start..].starts_with(b"br") || source[start..].starts_with(b"cr") {
        2
    } else {
        return None;
    };

    let mut i = start + prefix_len;
    let mut hashes = 0usize;
    while source.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    if source.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;

    while i < source.len() {
        if source[i] == b'"' {
            let close_start = i;
            i += 1;
            let mut matched = 0usize;
            while matched < hashes && source.get(i) == Some(&b'#') {
                matched += 1;
                i += 1;
            }
            if matched == hashes {
                marks[start..i].fill(PROTECTED);
                return Some(i);
            }
            // Retry right after the quote in case a closing sequence overlaps.
            i = close_start + 1;
        } else {
            i += 1;
        }
    }

    marks[start..source.len()].fill(PROTECTED);
    Some(source.len())
}

fn try_char_literal(source: &[u8], marks: &mut [u8], start: usize) -> Option<usize> {
    let next = *source.get(start + 1)?;
    if matches!(next, b'\n' | b'\r') {
        return None;
    }

    if next == b'\\' {
        let mut i = start + 2;
        while i < source.len() && !matches!(source[i], b'\n' | b'\r') {
            if source[i] == b'\'' {
                let end = i + 1;
                marks[start..end].fill(PROTECTED);
                return Some(end);
            }
            // Cap scan length so a stray `'\` can't consume the rest of the line.
            if i - start > 12 {
                return None;
            }
            i += 1;
        }
        return None;
    }

    let rest = std::str::from_utf8(&source[start + 1..]).ok()?;
    let ch = rest.chars().next()?;
    let close = start + 1 + ch.len_utf8();
    if source.get(close) == Some(&b'\'') {
        let end = close + 1;
        marks[start..end].fill(PROTECTED);
        return Some(end);
    }

    None
}
