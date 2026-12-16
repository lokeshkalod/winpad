//! Memory-efficient Gap Buffer text engine with line-offset cache and undo stack.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Lf => "Unix (LF)",
            LineEnding::Crlf => "Windows (CRLF)",
        }
    }
}

#[derive(Clone)]
enum EditOp {
    Insert { pos: usize, text: String },
    Delete { pos: usize, text: String },
}

pub struct TextBuffer {
    /// Contiguous UTF-8 storage with a gap `[gap_start..gap_end]`.
    buf: Vec<u8>,
    gap_start: usize,
    gap_end: usize,
    /// Byte offsets of the start of each logical line (in logical document coordinates).
    line_starts: Vec<usize>,
    lines_dirty: bool,
    undo_stack: Vec<EditOp>,
    pub line_ending: LineEnding,
    pub dirty: bool,
}

impl TextBuffer {
    pub fn new() -> Self {
        Self {
            buf: vec![0; 256],
            gap_start: 0,
            gap_end: 256,
            line_starts: vec![0],
            lines_dirty: false,
            undo_stack: Vec::new(),
            line_ending: LineEnding::Lf,
            dirty: false,
        }
    }

    pub fn from_string(raw: String) -> Self {
        let line_ending = if raw.contains("\r\n") {
            LineEnding::Crlf
        } else {
            LineEnding::Lf
        };
        let normalized = if line_ending == LineEnding::Crlf {
            raw.replace("\r\n", "\n")
        } else {
            raw
        };
        let mut bytes = normalized.into_bytes();
        let len = bytes.len();
        let extra = 256;
        bytes.resize(len + extra, 0);
        let mut tb = Self {
            buf: bytes,
            gap_start: len,
            gap_end: len + extra,
            line_starts: Vec::new(),
            lines_dirty: true,
            undo_stack: Vec::new(),
            line_ending,
            dirty: false,
        };
        tb.ensure_lines();
        tb
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.buf.len() - (self.gap_end - self.gap_start)
    }

    fn gap_len(&self) -> usize {
        self.gap_end - self.gap_start
    }

    fn move_gap(&mut self, pos: usize) {
        let pos = pos.min(self.len());
        if pos == self.gap_start {
            return;
        }
        if pos < self.gap_start {
            let count = self.gap_start - pos;
            self.buf.copy_within(pos..self.gap_start, self.gap_end - count);
            self.gap_start -= count;
            self.gap_end -= count;
        } else {
            let count = pos - self.gap_start;
            self.buf.copy_within(self.gap_end..self.gap_end + count, self.gap_start);
            self.gap_start += count;
            self.gap_end += count;
        }
    }

    fn ensure_gap(&mut self, needed: usize) {
        if self.gap_len() >= needed {
            return;
        }
        let old_len = self.buf.len();
        let grow = needed.max(256).max(old_len / 2);
        let new_len = old_len + grow;
        let tail_len = old_len - self.gap_end;
        self.buf.resize(new_len, 0);
        if tail_len > 0 {
            self.buf.copy_within(self.gap_end..old_len, new_len - tail_len);
        }
        self.gap_end = new_len - tail_len;
    }

    pub fn insert_str(&mut self, pos: usize, s: &str, record_undo: bool) {
        if s.is_empty() {
            return;
        }
        let pos = self.clamp_char_boundary(pos);
        self.move_gap(pos);
        let bytes = s.as_bytes();
        self.ensure_gap(bytes.len());
        self.buf[self.gap_start..self.gap_start + bytes.len()].copy_from_slice(bytes);
        self.gap_start += bytes.len();
        self.lines_dirty = true;
        self.dirty = true;
        if record_undo {
            if self.undo_stack.len() >= 256 {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(EditOp::Insert {
                pos,
                text: s.to_string(),
            });
        }
    }

    pub fn delete_range(&mut self, start: usize, end: usize, record_undo: bool) {
        let start = self.clamp_char_boundary(start);
        let end = self.clamp_char_boundary(end);
        if start >= end {
            return;
        }
        let deleted = if record_undo {
            Some(self.slice_string(start, end))
        } else {
            None
        };
        self.move_gap(start);
        self.gap_end += end - start;
        self.lines_dirty = true;
        self.dirty = true;
        if let Some(text) = deleted {
            if self.undo_stack.len() >= 256 {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(EditOp::Delete { pos: start, text });
        }
    }

    pub fn undo(&mut self) -> Option<usize> {
        let op = self.undo_stack.pop()?;
        match op {
            EditOp::Insert { pos, text } => {
                self.delete_range(pos, pos + text.len(), false);
                Some(pos)
            }
            EditOp::Delete { pos, text } => {
                let end = pos + text.len();
                self.insert_str(pos, &text, false);
                Some(end)
            }
        }
    }

    #[inline]
    pub fn byte_at(&self, pos: usize) -> u8 {
        if pos < self.gap_start {
            self.buf[pos]
        } else {
            self.buf[pos + self.gap_len()]
        }
    }

    pub fn clamp_char_boundary(&self, mut pos: usize) -> usize {
        let len = self.len();
        if pos >= len {
            return len;
        }
        while pos > 0 && (self.byte_at(pos) & 0xC0) == 0x80 {
            pos -= 1;
        }
        pos
    }

    pub fn prev_char_boundary(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let mut p = pos.min(self.len()) - 1;
        while p > 0 && (self.byte_at(p) & 0xC0) == 0x80 {
            p -= 1;
        }
        p
    }

    pub fn next_char_boundary(&self, pos: usize) -> usize {
        let len = self.len();
        if pos >= len {
            return len;
        }
        let mut p = pos + 1;
        while p < len && (self.byte_at(p) & 0xC0) == 0x80 {
            p += 1;
        }
        p
    }

    pub fn slice_string(&self, start: usize, end: usize) -> String {
        let start = start.min(self.len());
        let end = end.min(self.len());
        if start >= end {
            return String::new();
        }
        let mut out = Vec::with_capacity(end - start);
        if end <= self.gap_start {
            out.extend_from_slice(&self.buf[start..end]);
        } else if start >= self.gap_start {
            let g = self.gap_len();
            out.extend_from_slice(&self.buf[start + g..end + g]);
        } else {
            out.extend_from_slice(&self.buf[start..self.gap_start]);
            out.extend_from_slice(&self.buf[self.gap_end..end + self.gap_len()]);
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    pub fn to_save_string(&self) -> String {
        let s = self.slice_string(0, self.len());
        if self.line_ending == LineEnding::Crlf {
            s.replace('\n', "\r\n")
        } else {
            s
        }
    }

    pub fn ensure_lines(&mut self) {
        if !self.lines_dirty {
            return;
        }
        self.line_starts.clear();
        self.line_starts.push(0);
        let len = self.len();
        for i in 0..len {
            if self.byte_at(i) == b'\n' {
                self.line_starts.push(i + 1);
            }
        }
        self.lines_dirty = false;
    }

    pub fn line_count(&mut self) -> usize {
        self.ensure_lines();
        self.line_starts.len()
    }

    pub fn line_range(&mut self, line_idx: usize) -> (usize, usize) {
        self.ensure_lines();
        let start = self.line_starts[line_idx];
        let end = if line_idx + 1 < self.line_starts.len() {
            self.line_starts[line_idx + 1] - 1 // exclude '\n'
        } else {
            self.len()
        };
        (start, end)
    }

    /// Returns 0-based (line, col_chars) for a byte offset.
    pub fn pos_to_line_col(&mut self, pos: usize) -> (usize, usize) {
        self.ensure_lines();
        let pos = pos.min(self.len());
        let line = match self.line_starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[line];
        let col = self.slice_string(line_start, pos).chars().count();
        (line, col)
    }

    pub fn line_col_to_pos(&mut self, line: usize, col_chars: usize) -> usize {
        self.ensure_lines();
        let line = line.min(self.line_starts.len().saturating_sub(1));
        let (start, end) = self.line_range(line);
        let line_str = self.slice_string(start, end);
        let mut byte_off = 0;
        for (i, ch) in line_str.chars().enumerate() {
            if i >= col_chars {
                break;
            }
            byte_off += ch.len_utf8();
        }
        start + byte_off
    }

    pub fn find_next(&self, query: &str, from_pos: usize, match_case: bool) -> Option<(usize, usize)> {
        if query.is_empty() {
            return None;
        }
        let full = self.slice_string(0, self.len());
        let from = from_pos.min(full.len());
        if match_case {
            if let Some(idx) = full[from..].find(query) {
                return Some((from + idx, from + idx + query.len()));
            }
            if let Some(idx) = full[..from].find(query) {
                return Some((idx, idx + query.len()));
            }
        } else {
            let full_l = full.to_lowercase();
            let q_l = query.to_lowercase();
            let from_char = full[..from].chars().count();
            let from_l: usize = full_l.chars().take(from_char).map(|c| c.len_utf8()).sum();
            if let Some(idx) = full_l[from_l..].find(&q_l) {
                let char_start = full_l[..from_l + idx].chars().count();
                let char_len = q_l.chars().count();
                let b_start: usize = full.chars().take(char_start).map(|c| c.len_utf8()).sum();
                let b_end: usize = full.chars().take(char_start + char_len).map(|c| c.len_utf8()).sum();
                return Some((b_start, b_end));
            }
            if let Some(idx) = full_l[..from_l].find(&q_l) {
                let char_start = full_l[..idx].chars().count();
                let char_len = q_l.chars().count();
                let b_start: usize = full.chars().take(char_start).map(|c| c.len_utf8()).sum();
                let b_end: usize = full.chars().take(char_start + char_len).map(|c| c.len_utf8()).sum();
                return Some((b_start, b_end));
            }
        }
        None
    }
}
