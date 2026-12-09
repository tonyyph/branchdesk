//! Splits a byte stream into lines without ever holding more than
//! `max_line_bytes` of one line. Pure; no I/O.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLine {
    /// At most `max_line_bytes`, without the line ending.
    pub bytes: Vec<u8>,
    /// The line was longer; the rest was discarded.
    pub truncated: bool,
    /// The stream ended without a final newline.
    pub partial: bool,
    /// Length of the line as received (before truncation).
    pub len: usize,
}

#[derive(Debug)]
pub struct Framer {
    buf: Vec<u8>,
    max: usize,
    /// Bytes of the current line discarded past `max`.
    overflow: usize,
}

impl Framer {
    pub fn new(max_line_bytes: usize) -> Self {
        Self {
            buf: Vec::new(),
            max: max_line_bytes.max(1),
            overflow: 0,
        }
    }

    /// Feeds a chunk; complete lines are appended to `out`.
    pub fn push(&mut self, mut chunk: &[u8], out: &mut Vec<RawLine>) {
        while !chunk.is_empty() {
            match chunk.iter().position(|&b| b == b'\n') {
                Some(i) => {
                    self.take(&chunk[..i]);
                    out.push(self.emit(false));
                    chunk = &chunk[i + 1..];
                }
                None => {
                    self.take(chunk);
                    break;
                }
            }
        }
    }

    /// End of stream: the unterminated rest, if any, as a partial line.
    pub fn finish(&mut self) -> Option<RawLine> {
        if self.buf.is_empty() && self.overflow == 0 {
            return None;
        }
        Some(self.emit(true))
    }

    fn take(&mut self, part: &[u8]) {
        let room = self.max.saturating_sub(self.buf.len());
        let n = room.min(part.len());
        self.buf.extend_from_slice(&part[..n]);
        self.overflow += part.len() - n;
    }

    fn emit(&mut self, partial: bool) -> RawLine {
        let mut bytes = std::mem::take(&mut self.buf);
        let len = bytes.len() + self.overflow;
        let truncated = self.overflow > 0;
        self.overflow = 0;
        if !truncated && bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        RawLine {
            bytes,
            truncated,
            partial,
            len,
        }
    }
}
