//! On-disk block format: names once per block, then fixed-size records, optionally zstd framed.
use super::Sample;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

const MAGIC: &[u8; 4] = b"SPS1";
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
const NO_DURATION: u64 = u64::MAX;
const LEVEL: i32 = 1;
const RECORD_BYTES: usize = 57;

/// Blocks stay available to concurrent dumps. Sort their references in
/// arrival order for ties, avoiding a second allocation of all events.
pub(super) fn ordered(blocks: &[Arc<Vec<Sample>>]) -> Vec<&Sample> {
    let count = blocks.iter().map(|block| block.len()).sum();
    let mut samples: Vec<&Sample> = Vec::with_capacity(count);
    for block in blocks {
        samples.extend(block.iter());
    }

    samples.sort_by_key(|sample| sample.timestamp_ns);
    samples
}

/// Serialize `samples`; the result is a zstd frame when `libzstd` is available.
pub(super) fn encode(samples: &[&Sample]) -> Vec<u8> {
    let mut names: Vec<&'static str> = Vec::new();
    let mut index: HashMap<&'static str, u32> = HashMap::new();

    // Remember each dictionary key for the record pass below.
    let mut keys = Vec::with_capacity(samples.len());
    let mut previous = None;

    for sample in samples {
        let key = match previous {
            Some((name, key)) if name == sample.name => key,
            _ => *index.entry(sample.name).or_insert_with(|| {
                names.push(sample.name);
                u32::try_from(names.len() - 1).unwrap_or(u32::MAX)
            }),
        };
        previous = Some((sample.name, key));
        keys.push(key);
    }

    // Magic, two counts and length-prefixed names precede the fixed records.
    let header = 12
        + names
            .iter()
            .map(|name| 2 + name.len().min(usize::from(u16::MAX)))
            .sum::<usize>();
    let mut out = Vec::with_capacity(samples.len() * RECORD_BYTES + header);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&u32::try_from(names.len()).unwrap_or(0).to_le_bytes());

    known_names().lock().unwrap().extend(names.iter().copied());
    for name in names {
        let bytes = &name.as_bytes()[..name.len().min(usize::from(u16::MAX))];
        out.extend_from_slice(&u16::try_from(bytes.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(bytes);
    }

    out.extend_from_slice(&u32::try_from(samples.len()).unwrap_or(0).to_le_bytes());

    for (sample, key) in samples.iter().zip(keys) {
        let mut record = [0u8; RECORD_BYTES];
        record[..4].copy_from_slice(&key.to_le_bytes());
        record[4..12].copy_from_slice(&sample.timestamp_ns.to_le_bytes());
        record[12..20].copy_from_slice(&sample.duration_ns.unwrap_or(NO_DURATION).to_le_bytes());

        for (field, arg) in record[20..52]
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip(sample.args)
        {
            field.copy_from_slice(&arg.to_le_bytes());
        }

        let thread = u32::try_from(sample.thread).unwrap_or(u32::MAX);
        record[52..56].copy_from_slice(&thread.to_le_bytes());
        record[56] = u8::from(sample.counter);
        out.extend_from_slice(&record);
    }

    stilra_sys_net::zstd::compress(&out, LEVEL).unwrap_or(out)
}

// Only this process's writer creates replayable segments. Never leak file-supplied names.
fn known_names() -> &'static Mutex<std::collections::HashSet<&'static str>> {
    static NAMES: OnceLock<Mutex<std::collections::HashSet<&'static str>>> = OnceLock::new();
    NAMES.get_or_init(Mutex::default)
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
        unpacked = stilra_sys_net::zstd::decompress(file)?;
        &unpacked[..]
    } else {
        file
    };

    let mut reader = Reader(data);

    if reader.take(4)? != MAGIC {
        return None;
    }

    let mut names = Vec::new();
    let known = known_names().lock().unwrap();

    for _ in 0..reader.u32()? {
        let length = reader.u16()?;
        names.push(*known.get(std::str::from_utf8(reader.take(length)?).ok()?)?);
    }

    drop(known);
    let count = reader.u32()?;
    let length = usize::try_from(count).ok()?;
    if length.checked_mul(RECORD_BYTES)? != reader.0.len() {
        return None;
    }

    let mut samples = Vec::with_capacity(length);

    for _ in 0..count {
        let name = *names.get(usize::try_from(reader.u32()?).ok()?)?;
        let timestamp_ns = reader.u64()?;
        let duration = reader.u64()?;
        let args = [reader.u64()?, reader.u64()?, reader.u64()?, reader.u64()?];
        let thread = usize::try_from(reader.u32()?).ok()?;
        let counter = match reader.take(1)?[0] {
            0 => false,
            1 => true,
            _ => return None,
        };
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
    fn merging_blocks_preserves_ties_and_repeated_names_without_copying_events() {
        let sample = |timestamp_ns, name, id| Sample {
            name,
            timestamp_ns,
            duration_ns: Some(id),
            args: [id, 1, 2, 3],
            thread: id as usize,
            counter: id.is_multiple_of(2),
        };
        let blocks = [
            Arc::new(vec![sample(7, "a", 1), sample(5, "a", 2)]),
            Arc::new(vec![sample(7, "b", 3), sample(9, "a", 4)]),
        ];
        let events = ordered(&blocks);
        let expected = [&blocks[0][1], &blocks[0][0], &blocks[1][0], &blocks[1][1]];
        assert_eq!(events.len(), expected.len());
        assert!(
            events
                .iter()
                .zip(expected)
                .all(|(&event, original)| std::ptr::eq(event, original))
        );

        let decoded = decode(&encode(&events)).unwrap();
        assert_eq!(decoded.len(), expected.len());
        for (sample, original) in decoded.iter().zip(expected) {
            assert_eq!(sample.name, original.name);
            assert_eq!(sample.timestamp_ns, original.timestamp_ns);
            assert_eq!(sample.duration_ns, original.duration_ns);
            assert_eq!(sample.thread, original.thread);
            assert_eq!(sample.args, original.args);
            assert_eq!(sample.counter, original.counter);
        }
    }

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
        let back = decode(&encode(&samples.each_ref())).unwrap();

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
        assert!(decode(b"SPS1\0\0\0\0\0\0\0\0x").is_none());
    }
}
