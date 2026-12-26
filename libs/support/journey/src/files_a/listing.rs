use std::io::BufRead;

#[derive(Default)]
pub(super) struct Listing {
    pub(super) consumed: u64,
    partial: Vec<u8>,
    found: bool,
}

impl Listing {
    pub(super) fn advance(&mut self, reader: &mut impl BufRead, entry: &str, path: &str) -> bool {
        while reader
            .read_until(b'\n', &mut self.partial)
            .expect("read app log")
            != 0
        {
            if !self.partial.ends_with(b"\n") {
                return false;
            }

            self.consumed += self.partial.len() as u64;
            let line = String::from_utf8_lossy(&self.partial);
            if self.found && line.starts_with("files-presented") {
                return true;
            }

            self.found |= line.starts_with(entry) && line.contains(path);
            self.partial.clear();
        }
        false
    }
}

pub(super) fn contains_new(
    log: &mut impl std::io::Read,
    tail: &mut Vec<u8>,
    needle: &[u8],
) -> bool {
    use std::io::Read;
    log.take(1 << 20).read_to_end(tail).expect("read app log");
    if needle.is_empty() || super::has(tail, needle) {
        return true;
    }

    tail.drain(..tail.len().saturating_sub(needle.len() - 1));
    false
}

pub(super) fn acknowledged(log: &mut impl BufRead, partial: &mut Vec<u8>) -> bool {
    while log.read_until(b'\n', partial).expect("read app ack") != 0 {
        if partial.starts_with(b"files-frame ") || partial.starts_with(b"files-idle") {
            return true;
        }
        if !partial.ends_with(b"\n") {
            break;
        }

        partial.clear();
    }
    false
}

use super::{Compositor, Journey, Path};
pub(super) fn consume<C: Compositor>(
    journey: &mut Journey<C>,
    app: usize,
    path: &Path,
    entry: &str,
) {
    let path = format!("path={:?}", path.to_str().expect("utf-8"));
    let mut cursor = Listing::default();
    let source = journey.app(app);
    let mut reader = std::io::BufReader::new(source.log_reader());
    std::io::Seek::seek(&mut reader, std::io::SeekFrom::Start(source.listed_bytes))
        .expect("seek app log");
    cursor.consumed = source.listed_bytes;
    journey.until(&format!("Files to list {path} ({entry})"), |_| {
        cursor.advance(&mut reader, entry, &path)
    });
    journey.app(app).listed_bytes = cursor.consumed;
}
