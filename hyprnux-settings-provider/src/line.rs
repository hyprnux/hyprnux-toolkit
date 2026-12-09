//! The framing (spec 8.4.3): one JSON object in UTF-8 per line, ended by
//! `\n`, at most [`MAX_LINE`] bytes.

use std::io::{BufRead, ErrorKind, Write};

use serde_json::Value;

use crate::{Fault, MAX_LINE};

/// Reads one JSON object per line from `inner`, never holding more than
/// its limit of one line: a longer line is refused as soon as it is seen,
/// without reading the rest of it.
pub struct LineReader<R: BufRead> {
    inner: R,
    limit: usize,
    line: Vec<u8>,
}

impl<R: BufRead> LineReader<R> {
    /// A reader of lines of at most [`MAX_LINE`] bytes.
    pub fn new(inner: R) -> Self {
        Self::with_limit(inner, MAX_LINE)
    }

    /// A reader of lines of at most `limit` bytes, their `\n` left out.
    pub fn with_limit(inner: R, limit: usize) -> Self {
        Self {
            inner,
            limit,
            line: Vec::new(),
        }
    }

    /// The next line's object, or `None` at the end of the stream.
    /// Refused: a line over the limit, a stream ending without its last
    /// `\n`, a line that is not UTF-8, not JSON or not one object.
    pub fn read(&mut self) -> Result<Option<Value>, Fault> {
        self.line.clear();
        loop {
            let available = match self.inner.fill_buf() {
                Ok(available) => available,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(Fault::io(&e)),
            };
            if available.is_empty() {
                return if self.line.is_empty() {
                    Ok(None)
                } else {
                    Err(Fault::Truncated)
                };
            }
            let (piece, ended) = match available.iter().position(|&b| b == b'\n') {
                Some(end) => (&available[..end], true),
                None => (available, false),
            };
            if self.line.len() + piece.len() > self.limit {
                return Err(Fault::LineTooLong(self.limit));
            }
            self.line.extend_from_slice(piece);
            let used = piece.len() + usize::from(ended);
            self.inner.consume(used);
            if ended {
                break;
            }
        }
        let text = std::str::from_utf8(&self.line).map_err(|_| Fault::NotUtf8)?;
        match serde_json::from_str::<Value>(text) {
            Ok(value @ Value::Object(_)) => Ok(Some(value)),
            Ok(_) => Err(Fault::NotObject),
            Err(e) => Err(Fault::NotJson(e.to_string())),
        }
    }

    /// The stream behind the reader.
    pub fn into_inner(self) -> R {
        self.inner
    }
}

/// Writes `message` as one line: compact JSON, then `\n`, then a flush.
/// Refused before anything is written: a message whose line would be over
/// [`MAX_LINE`] bytes.
pub fn write_line<W: Write>(out: &mut W, message: &Value) -> Result<(), Fault> {
    let mut line = serde_json::to_vec(message).map_err(|e| Fault::Shape(e.to_string()))?;
    if line.len() > MAX_LINE {
        return Err(Fault::LineTooLong(MAX_LINE));
    }
    line.push(b'\n');
    out.write_all(&line).map_err(|e| Fault::io(&e))?;
    out.flush().map_err(|e| Fault::io(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines(input: &[u8], limit: usize) -> Vec<Result<Option<Value>, Fault>> {
        // A small buffer, so that a line spans several fills.
        let mut reader = LineReader::with_limit(std::io::BufReader::with_capacity(3, input), limit);
        let mut out = Vec::new();
        loop {
            let next = reader.read();
            let stop = !matches!(next, Ok(Some(_)));
            out.push(next);
            if stop {
                return out;
            }
        }
    }

    #[test]
    fn one_object_per_line_then_the_end() {
        assert_eq!(
            lines(b"{\"a\":1}\n{ \"b\" : [2] }\n", 64),
            [
                Ok(Some(json!({"a": 1}))),
                Ok(Some(json!({"b": [2]}))),
                Ok(None)
            ]
        );
        assert_eq!(lines(b"", 64), [Ok(None)]);
    }

    #[test]
    fn a_bad_line_is_a_fault() {
        assert_eq!(lines(b"{\"a\":1}", 64), [Err(Fault::Truncated)]);
        assert_eq!(lines(b"[1]\n", 64), [Err(Fault::NotObject)]);
        assert_eq!(lines(b"\xff{}\n", 64), [Err(Fault::NotUtf8)]);
        assert!(matches!(lines(b"{\n", 64)[0], Err(Fault::NotJson(_))));
        assert!(matches!(lines(b"\n", 64)[0], Err(Fault::NotJson(_))));
        assert!(matches!(lines(b"{}{}\n", 64)[0], Err(Fault::NotJson(_))));
    }

    #[test]
    fn the_limit_counts_the_line_without_its_newline() {
        let at = format!("{{\"a\":\"{}\"}}\n", "x".repeat(10));
        let size = at.len() - 1;
        assert!(matches!(lines(at.as_bytes(), size)[0], Ok(Some(_))));
        assert_eq!(
            lines(at.as_bytes(), size - 1)[0],
            Err(Fault::LineTooLong(size - 1))
        );
        // Refused without a newline in sight: the reader never waits for
        // the end of a line already too long.
        let endless = vec![b'x'; 100];
        assert_eq!(lines(&endless, 10)[0], Err(Fault::LineTooLong(10)));
    }

    #[test]
    fn a_line_is_written_compact_with_its_newline() {
        let mut out = Vec::new();
        write_line(&mut out, &json!({"id": 0, "result": {"ok": true}})).unwrap();
        assert_eq!(out, b"{\"id\":0,\"result\":{\"ok\":true}}\n");
        let huge = json!({"x": "y".repeat(MAX_LINE)});
        let mut out = Vec::new();
        assert_eq!(
            write_line(&mut out, &huge),
            Err(Fault::LineTooLong(MAX_LINE))
        );
        assert!(out.is_empty(), "nothing written");
    }
}
