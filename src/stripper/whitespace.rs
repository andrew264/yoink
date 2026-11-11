use super::{ELIDED, PROTECTED, REMOVED};

pub fn normalize(source: &[u8], marks: &[u8]) -> String {
    let mut output = Vec::with_capacity(source.len());
    let mut start = 0;
    let mut blank_lines = 0;
    while start < source.len() {
        let end = source[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(source.len(), |n| start + n + 1);
        let mut line: Vec<u8> = Vec::with_capacity(end - start);
        let mut line_marks = Vec::with_capacity(end - start);
        let mut protected = false;
        let mut removed = false;
        let mut i = start;
        while i < end {
            if marks[i] == ELIDED {
                removed = true;
                i += 1;
                continue;
            }
            if marks[i] == REMOVED {
                removed = true;
                let first = i;
                while i < end && marks[i] == REMOVED && source[i] != b'\n' {
                    i += 1;
                }
                // A removed comment must not join tokens (a/**/b, +/**/+).
                if i > first
                    && source[first] == b'/'
                    && i < end
                    && source[i] != b'\n'
                    && !line.is_empty()
                    && !line.last().unwrap().is_ascii_whitespace()
                    && !source[i].is_ascii_whitespace()
                {
                    line.push(b' ');
                    line_marks.push(false);
                }
                if i < end && source[i] == b'\n' {
                    line.push(b'\n');
                    line_marks.push(false);
                    i += 1;
                }
                continue;
            }
            protected |= marks[i] == PROTECTED;
            if source[i] != b'\r' || marks[i] == PROTECTED || source.get(i + 1) != Some(&b'\n') {
                line.push(source[i]);
                line_marks.push(marks[i] == PROTECTED);
            }
            i += 1;
        }
        let blank = line.iter().all(u8::is_ascii_whitespace);
        if blank && removed {
            start = end;
            continue;
        }
        let newline = line.last() == Some(&b'\n');
        if newline {
            line.pop();
            line_marks.pop();
        }
        while line
            .last()
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r'))
            && line_marks.last() == Some(&false)
        {
            line.pop();
            line_marks.pop();
        }
        if newline {
            line.push(b'\n');
        }
        if blank && !protected {
            blank_lines += 1;
            if blank_lines > 1 {
                start = end;
                continue;
            }
        } else {
            blank_lines = 0;
        }
        output.extend(line);
        start = end;
    }
    // Only ASCII bytes and complete comment ranges are removed, preserving UTF-8.
    String::from_utf8(output).expect("cleanup preserves UTF-8")
}
