use super::super::{PROTECTED, line_comment, nested_block_comment};

const MAX_DEPTH: usize = 128;

pub fn scan(source: &[u8], marks: &mut [u8]) {
    Scanner {
        source,
        marks,
        depth: 0,
    }
    .code(0, false);
}

struct Scanner<'a> {
    source: &'a [u8],
    marks: &'a mut [u8],
    depth: usize,
}

impl Scanner<'_> {
    fn starts(&self, i: usize, text: &[u8]) -> bool {
        self.source[i..].starts_with(text)
    }

    fn code(&mut self, mut i: usize, stop_at_brace: bool) -> usize {
        if self.depth >= MAX_DEPTH {
            self.marks[i..].fill(PROTECTED);
            return self.source.len();
        }
        self.depth += 1;
        let mut brace_depth = 0usize;

        while i < self.source.len() {
            if self.starts(i, b"//") {
                i = line_comment(self.source, self.marks, i);
                continue;
            }
            if self.starts(i, b"/*") {
                i = nested_block_comment(self.source, self.marks, i);
                continue;
            }

            let b = self.source[i];
            if b == b'r'
                && (i == 0
                    || !(self.source[i - 1].is_ascii_alphanumeric()
                        || matches!(self.source[i - 1], b'_' | b'$')))
                && let Some(end) = self.try_raw_string(i)
            {
                i = end;
                continue;
            }

            match b {
                b'\'' | b'"' => {
                    let quote = b;
                    let triple = self.source.get(i + 1) == Some(&quote)
                        && self.source.get(i + 2) == Some(&quote);
                    i = self.string(i, quote, triple);
                }
                b'{' if stop_at_brace => {
                    brace_depth += 1;
                    i += 1;
                }
                b'}' if stop_at_brace => {
                    i += 1;
                    if brace_depth == 0 {
                        break;
                    }
                    brace_depth -= 1;
                }
                _ => i += 1,
            }
        }

        self.depth -= 1;
        i
    }

    fn try_raw_string(&mut self, start: usize) -> Option<usize> {
        let quote = *self.source.get(start + 1)?;
        if !matches!(quote, b'\'' | b'"') {
            return None;
        }
        let delim: &[u8] = if self.source.get(start + 2) == Some(&quote)
            && self.source.get(start + 3) == Some(&quote)
        {
            if quote == b'\'' { b"'''" } else { b"\"\"\"" }
        } else if quote == b'\'' {
            b"'"
        } else {
            b"\""
        };

        let mut i = start + 1 + delim.len();
        while i < self.source.len() {
            if self.starts(i, delim) {
                i += delim.len();
                self.marks[start..i].fill(PROTECTED);
                return Some(i);
            }
            if delim.len() == 1 && matches!(self.source[i], b'\n' | b'\r') {
                break;
            }
            i += 1;
        }

        self.marks[start..i].fill(PROTECTED);
        Some(i)
    }

    fn string(&mut self, start: usize, quote: u8, triple: bool) -> usize {
        let delim: &[u8] = match (quote, triple) {
            (b'\'', true) => b"'''",
            (b'\'', false) => b"'",
            (_, true) => b"\"\"\"",
            (_, false) => b"\"",
        };

        let mut segment = start;
        let mut i = start + delim.len();
        while i < self.source.len() {
            if self.source[i] == b'\\' {
                i = (i + 2).min(self.source.len());
            } else if self.starts(i, delim) {
                i += delim.len();
                self.marks[segment..i].fill(PROTECTED);
                return i;
            } else if self.starts(i, b"${") {
                self.marks[segment..i + 2].fill(PROTECTED);
                i = self.code(i + 2, true);
                segment = i;
            } else {
                i += 1;
            }
        }
        self.marks[segment..i].fill(PROTECTED);
        i
    }
}
