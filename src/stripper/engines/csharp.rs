use super::super::{PROTECTED, block_comment, line_comment, quoted};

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
                i = block_comment(self.source, self.marks, i);
                continue;
            }

            // C# 11+ raw and interpolated raw strings: `"""..."""`, `$"""..."""`, `$$"""..."""`.
            if let Some(end) = self.try_raw_string(i) {
                i = end;
                continue;
            }

            // Interpolated verbatim strings: `$@"..."` or `@$"..."`.
            if self.starts(i, b"$@\"") || self.starts(i, b"@$\"") {
                i = self.interpolated_string(i, i + 3, true);
                continue;
            }

            // Verbatim string: `@"..."`.
            if self.starts(i, b"@\"") {
                i = self.verbatim_string(i);
                continue;
            }

            // Interpolated string: `$"..."`.
            if self.starts(i, b"$\"") {
                i = self.interpolated_string(i, i + 2, false);
                continue;
            }

            match self.source[i] {
                b'"' | b'\'' => i = quoted(self.source, self.marks, i),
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

    fn verbatim_string(&mut self, start: usize) -> usize {
        let mut i = start + 2;
        while i < self.source.len() {
            if self.source[i] == b'"' {
                if self.source.get(i + 1) == Some(&b'"') {
                    i += 2;
                } else {
                    i += 1;
                    break;
                }
            } else {
                i += 1;
            }
        }
        self.marks[start..i].fill(PROTECTED);
        i
    }

    fn interpolated_string(&mut self, start: usize, body_start: usize, verbatim: bool) -> usize {
        let mut segment = start;
        let mut i = body_start;
        while i < self.source.len() {
            let b = self.source[i];
            if !verbatim && b == b'\\' {
                i = (i + 2).min(self.source.len());
            } else if b == b'"' {
                if verbatim && self.source.get(i + 1) == Some(&b'"') {
                    i += 2;
                } else {
                    i += 1;
                    self.marks[segment..i].fill(PROTECTED);
                    return i;
                }
            } else if b == b'{' {
                if self.source.get(i + 1) == Some(&b'{') {
                    i += 2;
                } else {
                    self.marks[segment..i + 1].fill(PROTECTED);
                    i = self.code(i + 1, true);
                    segment = i;
                }
            } else if b == b'}' && self.source.get(i + 1) == Some(&b'}') {
                i += 2;
            } else {
                i += 1;
            }
        }
        self.marks[segment..i].fill(PROTECTED);
        i
    }

    fn try_raw_string(&mut self, start: usize) -> Option<usize> {
        let mut i = start;
        let mut dollars = 0usize;
        while self.source.get(i) == Some(&b'$') {
            dollars += 1;
            i += 1;
        }

        let quotes_start = i;
        while self.source.get(i) == Some(&b'"') {
            i += 1;
        }
        let quote_count = i - quotes_start;
        if quote_count < 3 {
            return None;
        }

        let mut segment = start;
        while i < self.source.len() {
            if self.source[i] == b'"' {
                let run_start = i;
                while self.source.get(i) == Some(&b'"') {
                    i += 1;
                }
                if i - run_start >= quote_count {
                    self.marks[segment..i].fill(PROTECTED);
                    return Some(i);
                }
            } else if dollars > 0 && self.source[i] == b'{' {
                let run_start = i;
                while self.source.get(i) == Some(&b'{') {
                    i += 1;
                }
                let run_len = i - run_start;
                if run_len >= dollars {
                    self.marks[segment..i].fill(PROTECTED);
                    i = self.code(i, true);
                    // Consume any remaining closing braces of a multi-`$` interpolation.
                    let mut extra = dollars.saturating_sub(1);
                    while extra > 0 && self.source.get(i) == Some(&b'}') {
                        self.marks[i] = PROTECTED;
                        i += 1;
                        extra -= 1;
                    }
                    segment = i;
                }
            } else {
                i += 1;
            }
        }

        self.marks[segment..i].fill(PROTECTED);
        Some(i)
    }
}
