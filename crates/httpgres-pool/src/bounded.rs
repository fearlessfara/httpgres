//! Write adapter that rejects before the buffer would exceed a byte limit.

use std::io::{self, Write};

/// Wraps a `Vec<u8>` and fails writes that would push `len` past `max`.
///
/// Used so JSON encoding stops before allocating past `MAX_RESPONSE_BYTES`
/// rather than discovering the overflow only after a full serialise.
pub struct BoundedWrite<'a> {
    buf: &'a mut Vec<u8>,
    max: usize,
}

impl<'a> BoundedWrite<'a> {
    pub fn new(buf: &'a mut Vec<u8>, max: usize) -> Self {
        Self { buf, max }
    }
}

impl Write for BoundedWrite<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let next = self.buf.len().saturating_add(data.len());
        if next > self.max {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "response too large",
            ));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Map an I/O error from [`BoundedWrite`] into the pool's encode error string.
pub fn map_bounded_io(err: io::Error) -> String {
    if err.kind() == io::ErrorKind::WriteZero || err.to_string().contains("response too large") {
        "response too large".into()
    } else {
        err.to_string()
    }
}

/// Map serde_json write failures (may wrap [`BoundedWrite`] I/O errors).
pub fn map_json_write(err: serde_json::Error) -> String {
    let s = err.to_string();
    if s.contains("response too large") {
        "response too large".into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_before_exceeding() {
        let mut buf = Vec::new();
        let mut w = BoundedWrite::new(&mut buf, 4);
        w.write_all(b"abcd").unwrap();
        let err = w.write_all(b"e").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::WriteZero);
        assert_eq!(buf, b"abcd");
    }
}
