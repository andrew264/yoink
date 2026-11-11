mod engines;
mod registry;
mod whitespace;

use std::{borrow::Cow, path::Path};

const REMOVED: u8 = 1;
const PROTECTED: u8 = 2;
const ELIDED: u8 = 3;

pub fn clean_content<'a>(content: &'a str, path: &Path, enabled: bool) -> Cow<'a, str> {
    if !enabled {
        return Cow::Borrowed(content);
    }
    let mut marks = vec![0; content.len()];
    match registry::strategy(path) {
        registry::Strategy::JavaScript { jsx } => {
            engines::jsx_tsx::scan(content.as_bytes(), &mut marks, jsx);
        }
        registry::Strategy::Css => engines::c_like::scan(
            content.as_bytes(),
            &mut marks,
            engines::c_like::SyntaxConfig::CSS,
        ),
        registry::Strategy::Prisma => engines::c_like::scan(
            content.as_bytes(),
            &mut marks,
            engines::c_like::SyntaxConfig::PRISMA,
        ),
        registry::Strategy::Html => engines::html::scan(content.as_bytes(), &mut marks),
        registry::Strategy::None => {}
    }
    Cow::Owned(whitespace::normalize(content.as_bytes(), &marks))
}

/// Consume an escaped quoted literal, protecting its contents from cleanup.
fn quoted(source: &[u8], marks: &mut [u8], start: usize) -> usize {
    let quote = source[start];
    let mut end = start + 1;
    while end < source.len() {
        if source[end] == b'\\' {
            end = (end + 2).min(source.len());
        } else {
            end += 1;
            if source[end - 1] == quote {
                break;
            }
        }
    }
    marks[start..end].fill(PROTECTED);
    end
}

fn line_comment(source: &[u8], marks: &mut [u8], start: usize) -> usize {
    let mut end = start;
    while end < source.len() && !matches!(source[end], b'\n' | b'\r') {
        // JavaScript also recognizes U+2028 and U+2029 as line terminators.
        if source[end..].starts_with(&[0xe2, 0x80, 0xa8])
            || source[end..].starts_with(&[0xe2, 0x80, 0xa9])
        {
            break;
        }
        end += 1;
    }
    marks[start..end].fill(REMOVED);
    end
}

fn block_comment(source: &[u8], marks: &mut [u8], start: usize) -> usize {
    let mut end = start + 2;
    while end < source.len() && !source[end..].starts_with(b"*/") {
        end += 1;
    }
    end = (end + 2).min(source.len());
    marks[start..end].fill(REMOVED);
    end
}
