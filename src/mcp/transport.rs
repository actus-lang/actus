//! Line framing: one message per line, UTF-8, no embedded newline.

use std::io::{self, BufRead, Write};

use serde_json::Value;

/// Reads the next non-empty line from `reader`, without its line ending.
/// `None` is the end of the stream. A line that is not valid UTF-8 is still
/// returned: the parser reports it as a parse error.
pub(super) fn read_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    loop {
        let mut line = Vec::new();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        if !line.is_empty() {
            return Ok(Some(line));
        }
    }
}

/// Writes `message` as one line and flushes, so the client sees it at once.
/// The compact JSON text escapes every newline inside a string.
pub(super) fn write_message(writer: &mut impl Write, message: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, message).map_err(io::Error::from)?;
    writer.write_all(b"\n")?;
    writer.flush()
}
