use std::collections::HashMap;

use super::{HEADER_BYTES, Key, Record};

pub(super) fn parse_key(text: &str) -> Option<Key> {
    if text.len() != 16 {
        return None;
    }

    u64::from_str_radix(text, 16).ok().map(Key)
}

pub(super) fn parse_index(source: &str) -> Option<HashMap<Key, Record>> {
    let mut lines = source.lines();
    let count = lines.next()?.strip_prefix("ST01 ")?.parse::<usize>().ok()?;
    let mut index = HashMap::new();
    let mut total = 0_u64;

    for line in lines {
        let mut fields = line.split(' ');
        let key = parse_key(fields.next()?)?;
        let bytes = fields.next()?.parse().ok()?;
        let used = fields.next()?.parse().ok()?;
        total = total.checked_add(bytes)?;

        if bytes < HEADER_BYTES
            || used >= u64::MAX / 2
            || fields.next().is_some()
            || index
                .insert(
                    key,
                    Record {
                        bytes,
                        used,
                        version: 0,
                    },
                )
                .is_some()
        {
            return None;
        }
    }

    (index.len() == count).then_some(index)
}
