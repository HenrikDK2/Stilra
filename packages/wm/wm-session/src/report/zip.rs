//! Single-pass DEFLATE ZIP writer. Patch each local header in the private file
//! before publication, so even readers without data descriptor support can unpack it.
use flate2::{Compression, CrcReader, write::DeflateEncoder};
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

const LIMIT: u64 = u32::MAX as u64;
/// 1980-01-01 00:00: entries carry no clock, so equal inputs give equal bytes.
const DOS_DATE: u16 = 0x0021;

pub(super) struct Zip<W> {
    out: W,
    expanded: u64,
    entries: Vec<Entry>,
}

struct Entry {
    name: String,
    crc: u32,
    compressed: u32,
    size: u32,
    offset: u32,
}

fn too_big() -> io::Error {
    io::Error::other("report exceeds classic ZIP limits")
}

impl<W: Write + Seek> Zip<W> {
    pub(super) fn new(out: W) -> Self {
        Self {
            out,
            expanded: 0,
            entries: Vec::new(),
        }
    }

    fn add(&mut self, name: &str, input: impl Read, size: u64) -> io::Result<()> {
        let offset = self.out.stream_position()?;
        if size == LIMIT
            || size > LIMIT - self.expanded
            || offset >= LIMIT
            || self.entries.len() >= usize::from(u16::MAX - 1)
        {
            return Err(too_big());
        }
        let name_len = u16::try_from(name.len()).map_err(|_| too_big())?;
        let mut head = Vec::with_capacity(30 + name.len());
        head.extend(0x0403_4b50u32.to_le_bytes());
        head.extend([20, 0, 0, 8, 8, 0]); // version, flags (UTF-8 names), DEFLATE
        head.extend(0u16.to_le_bytes());
        head.extend(DOS_DATE.to_le_bytes());
        head.extend([0; 8]); // CRC and compressed length filled below
        head.extend((size as u32).to_le_bytes());
        head.extend(name_len.to_le_bytes());
        head.extend(0u16.to_le_bytes());
        head.extend(name.as_bytes());
        self.out.write_all(&head)?;

        // Capture at most the initial length even if the source is still growing.
        let mut source = CrcReader::new(input.take(size));
        let mut encoder = DeflateEncoder::new(&mut self.out, Compression::default());
        if io::copy(&mut source, &mut encoder)? != size {
            return Err(io::Error::other("file shrank while archiving"));
        }
        encoder.finish()?;
        let end = self.out.stream_position()?;
        if end > LIMIT {
            return Err(too_big());
        }
        let compressed = (end - offset - head.len() as u64) as u32;
        let crc = source.crc().sum();
        self.out.seek(SeekFrom::Start(offset + 14))?;
        self.out.write_all(&crc.to_le_bytes())?;
        self.out.write_all(&compressed.to_le_bytes())?;
        self.out.seek(SeekFrom::Start(end))?;
        self.expanded += size;
        self.entries.push(Entry {
            name: name.to_owned(),
            crc,
            compressed,
            size: size as u32,
            offset: offset as u32,
        });
        Ok(())
    }

    pub(super) fn add_bytes(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.add(name, data, data.len() as u64)
    }

    pub(super) fn add_file(&mut self, name: &str, path: &Path) -> io::Result<()> {
        let file = stilra_sys::fs::open_regular(path)?;
        let size = file.metadata()?.len();
        self.add(name, file, size)
    }

    pub(super) fn finish(mut self) -> io::Result<W> {
        let start = self.out.stream_position()?;
        let entries = std::mem::take(&mut self.entries);

        for entry in &entries {
            let mut head = Vec::with_capacity(46 + entry.name.len());
            head.extend(0x0201_4b50u32.to_le_bytes());
            head.extend([20, 0, 20, 0, 0, 8, 8, 0]);
            head.extend(0u16.to_le_bytes());
            head.extend(DOS_DATE.to_le_bytes());
            head.extend(entry.crc.to_le_bytes());
            head.extend(entry.compressed.to_le_bytes());
            head.extend(entry.size.to_le_bytes());
            head.extend((entry.name.len() as u16).to_le_bytes());
            head.extend([0; 8]); // extra, comment, disk, internal attributes
            head.extend((0o100_600u32 << 16).to_le_bytes());
            head.extend(entry.offset.to_le_bytes());
            head.extend(entry.name.as_bytes());
            self.out.write_all(&head)?;
        }

        let size = self.out.stream_position()? - start;

        if start + size + 22 > LIMIT {
            return Err(too_big());
        }

        let mut end = Vec::with_capacity(22);
        end.extend(0x0605_4b50u32.to_le_bytes());
        end.extend([0; 4]);
        end.extend((entries.len() as u16).to_le_bytes());
        end.extend((entries.len() as u16).to_le_bytes());
        end.extend((size as u32).to_le_bytes());
        end.extend((start as u32).to_le_bytes());
        end.extend(0u16.to_le_bytes());
        self.out.write_all(&end)?;
        self.out.flush()?;

        Ok(self.out)
    }
}

/// Member names and contents of an archive made here; how the tests open a report.
#[cfg(any(test, feature = "testing"))]
pub fn read_all(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let end = bytes.len() - 22;
    let count = usize::from(u16::from_le_bytes([bytes[end + 10], bytes[end + 11]]));
    let mut at = u32::from_le_bytes(bytes[end + 16..end + 20].try_into().unwrap()) as usize;
    let mut members = Vec::new();

    for _ in 0..count {
        let word =
            |from: usize| u32::from_le_bytes(bytes[at + from..at + from + 4].try_into().unwrap());
        let name_len = usize::from(u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]));
        assert_eq!(word(0), 0x0201_4b50);
        assert_eq!(&bytes[at + 10..at + 12], &[8, 0], "reports use DEFLATE");
        let compressed = word(20) as usize;
        let size = word(24) as usize;
        let offset = word(42) as usize;
        let name = String::from_utf8(bytes[at + 46..at + 46 + name_len].to_vec()).unwrap();
        let data = offset + 30 + name_len;
        assert_eq!(&bytes[offset + 8..offset + 26], &bytes[at + 10..at + 28]);
        let mut body = Vec::new();
        flate2::read::DeflateDecoder::new(&bytes[data..data + compressed])
            .read_to_end(&mut body)
            .unwrap();
        assert_eq!(body.len(), size);
        let mut crc = flate2::Crc::new();
        crc.update(&body);
        assert_eq!(crc.sum(), word(16), "crc of {name}");
        members.push((name, body));
        at += 46 + name_len;
    }

    members
}
