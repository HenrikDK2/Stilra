//! Minimal ZIP writer: stored entries (no compression), CRC-32, no ZIP64. Files are
//! streamed in two passes (checksum, copy) so a profile of hundreds of MiB is never held
//! in memory.
use std::{
    io::{self, Read, Seek, Write},
    path::Path,
};

const LIMIT: u64 = u32::MAX as u64;
/// 1980-01-01 00:00: entries carry no clock, so equal inputs give equal bytes.
const DOS_DATE: u16 = 0x0021;

pub(super) struct Zip<W: Write> {
    out: W,
    written: u64,
    entries: Vec<Entry>,
}

struct Entry {
    name: String,
    crc: u32,
    size: u32,
    offset: u32,
}

struct Crc {
    table: [u32; 256],
    value: u32,
}

impl Crc {
    fn new() -> Self {
        let mut table = [0; 256];

        for (index, slot) in table.iter_mut().enumerate() {
            let mut value = index as u32;

            for _ in 0..8 {
                value = if value & 1 == 1 {
                    0xEDB8_8320 ^ (value >> 1)
                } else {
                    value >> 1
                };
            }

            *slot = value;
        }

        Self { table, value: !0 }
    }

    fn update(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.value = self.table[usize::from((self.value as u8) ^ byte)] ^ (self.value >> 8);
        }
    }

    fn finish(&self) -> u32 {
        !self.value
    }
}

fn too_big() -> io::Error {
    io::Error::other("report entry or archive over 4 GiB")
}

impl<W: Write> Zip<W> {
    pub(super) fn new(out: W) -> Self {
        Self {
            out,
            written: 0,
            entries: Vec::new(),
        }
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.written += bytes.len() as u64;
        self.out.write_all(bytes)
    }

    fn header(&mut self, name: &str, crc: u32, size: u64) -> io::Result<()> {
        if size > LIMIT || self.written + size > LIMIT {
            return Err(too_big());
        }

        let mut head = Vec::with_capacity(30 + name.len());
        head.extend(0x0403_4b50u32.to_le_bytes());
        head.extend([20, 0, 0, 8, 0, 0]); // version, flags (UTF-8 names), stored
        head.extend(0u16.to_le_bytes());
        head.extend(DOS_DATE.to_le_bytes());
        head.extend(crc.to_le_bytes());
        head.extend((size as u32).to_le_bytes());
        head.extend((size as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend(0u16.to_le_bytes());
        head.extend(name.as_bytes());
        self.entries.push(Entry {
            name: name.to_owned(),
            crc,
            size: size as u32,
            offset: self.written as u32,
        });

        self.put(&head)
    }

    pub(super) fn add_bytes(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        let mut crc = Crc::new();
        crc.update(data);
        self.header(name, crc.finish(), data.len() as u64)?;

        self.put(data)
    }

    pub(super) fn add_file(&mut self, name: &str, path: &Path) -> io::Result<()> {
        let mut crc = Crc::new();
        let mut buffer = vec![0; 1 << 16];
        let mut size = 0u64;
        let mut file = stilra_sys::fs::open_regular(path)?;

        loop {
            let read = file.read(&mut buffer)?;

            if read == 0 {
                break;
            }

            crc.update(&buffer[..read]);
            size += read as u64;
        }

        self.header(name, crc.finish(), size)?;
        // A file that grew since the first pass is cut at the counted size.
        file.rewind()?;
        let mut file = file.take(size);
        let mut remaining = size;

        while remaining > 0 {
            let read = file.read(&mut buffer)?;

            if read == 0 {
                return Err(io::Error::other("file shrank while archiving"));
            }

            self.put(&buffer[..read])?;
            remaining -= read as u64;
        }

        Ok(())
    }

    pub(super) fn finish(mut self) -> io::Result<W> {
        let start = self.written;
        let entries = std::mem::take(&mut self.entries);

        for entry in &entries {
            let mut head = Vec::with_capacity(46 + entry.name.len());
            head.extend(0x0201_4b50u32.to_le_bytes());
            head.extend([20, 0, 20, 0, 0, 8, 0, 0]);
            head.extend(0u16.to_le_bytes());
            head.extend(DOS_DATE.to_le_bytes());
            head.extend(entry.crc.to_le_bytes());
            head.extend(entry.size.to_le_bytes());
            head.extend(entry.size.to_le_bytes());
            head.extend((entry.name.len() as u16).to_le_bytes());
            head.extend([0; 8]); // extra, comment, disk, internal attributes
            head.extend((0o100_600u32 << 16).to_le_bytes());
            head.extend(entry.offset.to_le_bytes());
            head.extend(entry.name.as_bytes());
            self.put(&head)?;
        }

        let size = self.written - start;

        if self.written > LIMIT || entries.len() > usize::from(u16::MAX) {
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
        self.put(&end)?;
        self.out.flush()?;

        Ok(self.out)
    }
}

/// Member names and contents of an archive made here; how the tests open a report.
#[cfg(test)]
pub(super) fn read_all(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let end = bytes.len() - 22;
    let count = usize::from(u16::from_le_bytes([bytes[end + 10], bytes[end + 11]]));
    let mut at = u32::from_le_bytes(bytes[end + 16..end + 20].try_into().unwrap()) as usize;
    let mut members = Vec::new();

    for _ in 0..count {
        let word =
            |from: usize| u32::from_le_bytes(bytes[at + from..at + from + 4].try_into().unwrap());
        let name_len = usize::from(u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]));
        assert_eq!(word(0), 0x0201_4b50);
        let size = word(24) as usize;
        let offset = word(42) as usize;
        let name = String::from_utf8(bytes[at + 46..at + 46 + name_len].to_vec()).unwrap();
        let data = offset + 30 + name_len;
        let mut crc = Crc::new();
        crc.update(&bytes[data..data + size]);
        assert_eq!(crc.finish(), word(16), "crc of {name}");
        members.push((name, bytes[data..data + size].to_vec()));
        at += 46 + name_len;
    }

    members
}
