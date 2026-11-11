use super::super::{ELIDED, PROTECTED, REMOVED, block_comment, line_comment, quoted};

pub fn scan(source: &[u8], marks: &mut [u8], jsx: bool) {
    Scanner {
        source,
        marks,
        jsx,
        depth: 0,
    }
    .code(0, false);
}

struct Scanner<'a> {
    source: &'a [u8],
    marks: &'a mut [u8],
    jsx: bool,
    depth: usize,
}

impl Scanner<'_> {
    fn starts(&self, i: usize, text: &[u8]) -> bool {
        self.source[i..].starts_with(text)
    }

    fn code(&mut self, mut i: usize, stop_at_brace: bool) -> usize {
        // Deeply nested or incomplete inputs should preserve content, not overflow.
        if self.depth >= 128 {
            self.marks[i..].fill(PROTECTED);
            return self.source.len();
        }
        self.depth += 1;
        let mut expression = true;
        let mut statement = !stop_at_brace;
        let mut control = false;
        let mut parens = Vec::new();
        let mut braces = Vec::new();
        let mut property = false;
        while i < self.source.len() {
            let b = self.source[i];
            if b.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            if self.starts(i, b"//") || (i == 0 && self.starts(i, b"#!")) {
                i = line_comment(self.source, self.marks, i);
                continue;
            }
            if self.starts(i, b"/*") {
                i = block_comment(self.source, self.marks, i);
                continue;
            }
            match b {
                b'\'' | b'"' => {
                    i = quoted(self.source, self.marks, i);
                    expression = false;
                    statement = false;
                }
                b'`' => {
                    i = self.template(i);
                    expression = false;
                    statement = false;
                }
                b'/' if expression => {
                    let end = self.regex(i);
                    expression = end == i + 1;
                    i = end;
                    statement = false;
                }
                b'<' if self.jsx && expression && self.looks_like_jsx(i) => {
                    i = self.element(i);
                    expression = false;
                    statement = false;
                }
                b'(' => {
                    parens.push(control);
                    control = false;
                    expression = true;
                    statement = false;
                    i += 1;
                }
                b')' => {
                    statement = parens.pop().unwrap_or(false);
                    expression = statement;
                    i += 1;
                }
                b'{' => {
                    braces.push(statement || !expression);
                    expression = true;
                    statement = true;
                    i += 1;
                }
                b'}' => {
                    i += 1;
                    if let Some(block) = braces.pop() {
                        expression = block;
                        statement = block;
                    } else if stop_at_brace {
                        break;
                    } else {
                        expression = true;
                        statement = true;
                    }
                }
                b';' => {
                    expression = true;
                    statement = true;
                    i += 1;
                }
                b']' => {
                    expression = false;
                    statement = false;
                    i += 1;
                }
                b'+' | b'-' if self.source.get(i + 1) == Some(&b) => {
                    // Prefix and postfix ++/-- retain the preceding expression state.
                    i += 2;
                }
                b'.' => {
                    expression = false;
                    property = true;
                    i += 1;
                }
                b'=' if self.starts(i, b"=>") => {
                    expression = true;
                    statement = true;
                    i += 2;
                }
                b'0'..=b'9' => {
                    i += 1;
                    while i < self.source.len()
                        && (self.source[i].is_ascii_alphanumeric()
                            || matches!(self.source[i], b'.' | b'_'))
                    {
                        i += 1;
                    }
                    expression = false;
                    statement = false;
                }
                _ if b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b >= 128 => {
                    let start = i;
                    i += 1;
                    while i < self.source.len()
                        && (self.source[i].is_ascii_alphanumeric()
                            || matches!(self.source[i], b'_' | b'$')
                            || self.source[i] >= 128)
                    {
                        i += 1;
                    }
                    let word = &self.source[start..i];
                    control = !property
                        && matches!(
                            word,
                            b"if" | b"while" | b"for" | b"with" | b"switch" | b"catch"
                        );
                    expression = !property
                        && (control
                            || matches!(
                                word,
                                b"return"
                                    | b"throw"
                                    | b"case"
                                    | b"delete"
                                    | b"void"
                                    | b"typeof"
                                    | b"new"
                                    | b"yield"
                                    | b"await"
                                    | b"in"
                                    | b"instanceof"
                                    | b"of"
                                    | b"else"
                                    | b"do"
                            ));
                    statement = !property && matches!(word, b"else" | b"do" | b"try" | b"finally");
                    property = false;
                }
                _ => {
                    expression = true;
                    statement = false;
                    i += 1;
                }
            }
        }
        self.depth -= 1;
        i
    }

    fn regex(&mut self, start: usize) -> usize {
        let mut i = start + 1;
        let mut class = false;
        while i < self.source.len() && !matches!(self.source[i], b'\n' | b'\r') {
            match self.source[i] {
                b'\\' => i = (i + 2).min(self.source.len()),
                b'[' => {
                    class = true;
                    i += 1;
                }
                b']' => {
                    class = false;
                    i += 1;
                }
                b'/' if !class => {
                    i += 1;
                    while i < self.source.len() && self.source[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    self.marks[start..i].fill(PROTECTED);
                    return i;
                }
                _ => i += 1,
            }
        }
        start + 1
    }

    fn template(&mut self, start: usize) -> usize {
        let mut i = start + 1;
        let mut segment = start;
        while i < self.source.len() {
            if self.source[i] == b'\\' {
                i = (i + 2).min(self.source.len());
            } else if self.source[i] == b'`' {
                i += 1;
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

    fn looks_like_jsx(&self, i: usize) -> bool {
        if self.starts(i, b"<>") {
            return true;
        }
        if !self.source.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            return false;
        }
        let mut end = i + 1;
        while end < self.source.len()
            && (self.source[end].is_ascii_alphanumeric()
                || matches!(self.source[end], b'.' | b'_' | b':' | b'-' | b'$'))
        {
            end += 1;
        }
        // TSX generic arrow parameters use a comma or an `extends` constraint.
        let mut next = end;
        while next < self.source.len() && self.source[next].is_ascii_whitespace() {
            next += 1;
        }
        !self.source[next..].starts_with(b",") && !self.source[next..].starts_with(b"extends ")
    }

    fn jsx_expression(&mut self, start: usize) -> usize {
        let end = self.code(start + 1, true);
        if self.source.get(end.wrapping_sub(1)) == Some(&b'}')
            && self.marks[start + 1..end - 1].contains(&REMOVED)
            && (start + 1..end - 1)
                .all(|i| self.marks[i] == REMOVED || self.source[i].is_ascii_whitespace())
        {
            self.marks[start..end].fill(ELIDED);
        }
        end
    }

    fn element(&mut self, start: usize) -> usize {
        if self.depth >= 128 {
            self.marks[start..].fill(PROTECTED);
            return self.source.len();
        }
        self.depth += 1;
        let end = self.element_inner(start);
        self.depth -= 1;
        end
    }

    fn element_inner(&mut self, start: usize) -> usize {
        let mut i = start + 1;
        while i < self.source.len() {
            if self.starts(i, b"//") {
                i = line_comment(self.source, self.marks, i);
                continue;
            }
            if self.starts(i, b"/*") {
                i = block_comment(self.source, self.marks, i);
                continue;
            }
            match self.source[i] {
                b'\'' | b'"' => {
                    // JSX attribute strings have no backslash escape syntax.
                    let quote = self.source[i];
                    let begin = i;
                    i += 1;
                    while i < self.source.len() && self.source[i] != quote {
                        i += 1;
                    }
                    i = (i + 1).min(self.source.len());
                    self.marks[begin..i].fill(PROTECTED);
                }
                b'{' => i = self.jsx_expression(i),
                b'/' if self.starts(i, b"/>") => return i + 2,
                b'>' => {
                    i += 1;
                    break;
                }
                _ => {
                    self.marks[i] = PROTECTED;
                    i += 1;
                }
            }
        }
        while i < self.source.len() {
            if self.starts(i, b"</") {
                while i < self.source.len() && self.source[i] != b'>' {
                    i += 1;
                }
                return (i + 1).min(self.source.len());
            }
            match self.source[i] {
                b'<' => i = self.element(i),
                b'{' => i = self.jsx_expression(i),
                _ => {
                    self.marks[i] = PROTECTED;
                    i += 1;
                }
            }
        }
        i
    }
}
