//! On-disk block format: names once per block, then fixed-size records, optionally zstd framed.
use super::Sample;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const MAGIC: &[u8; 4] = b"SPS1";
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
const NO_DURATION: u64 = u64::MAX;
const LEVEL: i32 = 1;

/// Serialize `samples`; the result is a zstd frame when `libzstd` is available.
pub(super) fn encode(samples: &[Sample]) -> Vec<u8> {
    let mut names: Vec<&'static str> = Vec::new();
    let mut index: HashMap<&'static str, u32> = HashMap::new();

    for sample in samples {
        index.entry(sample.name).or_insert_with(|| {
            names.push(sample.name);
            u32::try_from(names.len() - 1).unwrap_or(u32::MAX)
        });
    }

    let mut out = Vec::with_capacity(samples.len() * 57 + 64);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&u32::try_from(names.len()).unwrap_or(0).to_le_bytes());

    for name in names {
        let bytes = &name.as_bytes()[..name.len().min(usize::from(u16::MAX))];
        out.extend_from_slice(&u16::try_from(bytes.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(bytes);
    }

    out.extend_from_slice(&u32::try_from(samples.len()).unwrap_or(0).to_le_bytes());

    for sample in samples {
        out.extend_from_slice(&index[sample.name].to_le_bytes());
        out.extend_from_slice(&sample.timestamp_ns.to_le_bytes());
        out.extend_from_slice(&sample.duration_ns.unwrap_or(NO_DURATION).to_le_bytes());

        for arg in sample.args {
            out.extend_from_slice(&arg.to_le_bytes());
        }

        out.extend_from_slice(
            &u32::try_from(sample.thread)
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        out.push(u8::from(sample.counter));
    }

    stilra_sys::zstd::compress(&out, LEVEL).unwrap_or(out)
}

fn intern(name: &str) -> &'static str {
    static NAMES: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut names = NAMES.get_or_init(Mutex::default).lock().unwrap();

    if let Some(&known) = names.get(name) {
        return known;
    }

    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.insert(name.to_owned(), leaked);

    leaked
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(count)?;
        self.0 = tail;

        Some(head)
    }

    fn u16(&mut self) -> Option<usize> {
        Some(usize::from(u16::from_le_bytes(
            self.take(2)?.try_into().ok()?,
        )))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

/// Parse one block written by [`encode`]; `None` for truncated or foreign data.
pub(super) fn decode(file: &[u8]) -> Option<Vec<Sample>> {
    let unpacked;

    let data = if file.starts_with(&ZSTD_MAGIC) {
        unpacked = stilra_sys::zstd::decompress(file)?;
        &unpacked[..]
    } else {
        file
    };

    let mut reader = Reader(data);

    if reader.take(4)? != MAGIC {
        return None;
    }

    let mut names = Vec::new();

    for _ in 0..reader.u32()? {
        let length = reader.u16()?;
        names.push(intern(std::str::from_utf8(reader.take(length)?).ok()?));
    }

    let count = reader.u32()?;
    let mut samples = Vec::with_capacity(usize::try_from(count).ok()?.min(1 << 24));

    for _ in 0..count {
        let name = *names.get(usize::try_from(reader.u32()?).ok()?)?;
        let timestamp_ns = reader.u64()?;
        let duration = reader.u64()?;
        let args = [reader.u64()?, reader.u64()?, reader.u64()?, reader.u64()?];
        let thread = usize::try_from(reader.u32()?).ok()?;
        let counter = reader.take(1)?[0] != 0;
        samples.push(Sample {
            name,
            timestamp_ns,
            duration_ns: (duration != NO_DURATION).then_some(duration),
            args,
            thread,
            counter,
        });
    }

    Some(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_round_trip() {
        let samples = [
            Sample {
                name: "a",
                timestamp_ns: 5,
                duration_ns: Some(7),
                args: [1, 2, 3, 4],
                thread: 3,
                counter: false,
            },
            Sample {
                name: "b",
                timestamp_ns: 9,
                duration_ns: None,
                args: [0; 4],
                thread: 1,
                counter: true,
            },
        ];
        let back = decode(&encode(&samples)).unwrap();

        assert_eq!(back.len(), 2);
        assert_eq!(
            (back[0].name, back[0].duration_ns, back[0].args),
            ("a", Some(7), [1, 2, 3, 4])
        );
        assert_eq!(
            (back[1].name, back[1].duration_ns, back[1].counter),
            ("b", None, true)
        );
        assert!(decode(b"junk").is_none());
    }
}
