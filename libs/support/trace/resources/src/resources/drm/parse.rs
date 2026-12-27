//! Standard fdinfo keys, checked units and canonical memory categories.
use super::{
    CONFLICT, ENGINE_LIMIT, IDENTITY_ERROR, INVALID_NAME, INVALID_VALUE, NAME_LIMIT, Name,
    OVERFLOW, REGION_LIMIT, Sample, Tag,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Identity {
    device: Tag,
    client: u64,
}

fn lines(bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    bytes.split(|byte| *byte == b'\n').filter_map(|line| {
        let colon = line.iter().position(|byte| *byte == b':')?;
        Some((&line[..colon], line[colon + 1..].trim_ascii()))
    })
}

fn integer(bytes: &[u8]) -> Result<u64, u16> {
    if bytes.is_empty() {
        return Err(INVALID_VALUE);
    }

    bytes.iter().try_fold(0u64, |sum, &byte| {
        if !byte.is_ascii_digit() {
            return Err(INVALID_VALUE);
        }

        sum.checked_mul(10)
            .and_then(|sum| sum.checked_add(u64::from(byte - b'0')))
            .ok_or(OVERFLOW)
    })
}

fn scalar(bytes: &[u8]) -> Result<(u64, &[u8]), u16> {
    let mut parts = bytes
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|part| !part.is_empty());
    let value = integer(parts.next().unwrap_or_default())?;
    let unit = parts.next().unwrap_or_default();

    if parts.next().is_some() {
        return Err(INVALID_VALUE);
    }

    Ok((value, unit))
}

fn device(bytes: &[u8]) -> Result<Tag, u16> {
    let mut lowered = [0; 24];

    if bytes.len() > lowered.len() {
        return Err(IDENTITY_ERROR | NAME_LIMIT);
    }

    if bytes.len() != 12
        || bytes[4] != b':'
        || bytes[7] != b':'
        || bytes[10] != b'.'
        || bytes
            .iter()
            .enumerate()
            .any(|(index, byte)| !matches!(index, 4 | 7 | 10) && !byte.is_ascii_hexdigit())
        || !matches!(bytes[8], b'0' | b'1')
        || !(b'0'..=b'7').contains(&bytes[11])
    {
        return Err(IDENTITY_ERROR);
    }

    for (out, byte) in lowered.iter_mut().zip(bytes) {
        *out = byte.to_ascii_lowercase();
    }

    Ok(Tag::new(&lowered[..bytes.len()]))
}

pub(super) fn identity(bytes: &[u8]) -> Result<Identity, u16> {
    let (mut driver, mut client, mut pdev) = (None, None, None);

    for (key, value) in lines(bytes) {
        let duplicate = match key {
            b"drm-driver" => driver.replace(value).is_some(),
            b"drm-client-id" => client
                .replace(integer(value).map_err(|error| error | IDENTITY_ERROR)?)
                .is_some(),
            b"drm-pdev" => pdev.replace(device(value)?).is_some(),
            _ => false,
        };

        if duplicate {
            return Err(IDENTITY_ERROR);
        }
    }

    if driver.is_none_or(|driver| driver.is_empty()) {
        return Err(IDENTITY_ERROR);
    }

    Ok(Identity {
        // Without pdev the kernel contract requires globally unique client identifiers.
        device: pdev.unwrap_or_default(),
        client: client.ok_or(IDENTITY_ERROR)?,
    })
}

fn name(bytes: &[u8]) -> Result<Name, u16> {
    if bytes.is_empty()
        || bytes
            .iter()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        || std::str::from_utf8(bytes).is_err()
    {
        return Err(INVALID_NAME);
    }

    let tag = Tag::exact(bytes).ok_or(NAME_LIMIT)?;
    Name::intern(tag).ok_or(NAME_LIMIT)
}

fn category(key: &[u8]) -> Option<(usize, &[u8])> {
    if key.starts_with(b"drm-total-cycles-") {
        return None;
    }

    for (index, prefix) in [
        (0, &b"drm-total-"[..]),
        (1, b"drm-shared-"),
        (2, b"drm-resident-"),
        (2, b"drm-memory-"),
        (3, b"drm-active-"),
        (4, b"drm-purgeable-"),
    ] {
        if let Some(region) = key.strip_prefix(prefix) {
            return Some((index, region));
        }
    }

    None
}

fn memory_value(bytes: &[u8]) -> Result<u64, u16> {
    let (value, unit) = scalar(bytes)?;
    let multiplier = match unit {
        b"" | b"B" => 1,
        b"KiB" => 1024,
        b"MiB" => 1024 * 1024,
        _ => return Err(INVALID_VALUE),
    };

    value.checked_mul(multiplier).ok_or(OVERFLOW)
}

fn memory(sample: &mut Sample, region: &[u8], index: usize, bytes: &[u8]) -> Result<(), u16> {
    let name = name(region)?;
    let slot = sample
        .regions
        .iter()
        .position(|region| region.name == name)
        .or_else(|| {
            sample
                .regions
                .iter()
                .position(|region| region.name.is_empty())
        })
        .ok_or(REGION_LIMIT)?;
    let region = &mut sample.regions[slot];
    region.name = name;
    let mask = 1 << index;
    let duplicate = region.present & mask != 0;
    region.present |= mask;
    let value = match memory_value(bytes) {
        Ok(value) => value,
        Err(flag) => {
            region.invalid |= mask;
            return Err(flag);
        }
    };

    if duplicate && region.values[index] != value {
        region.invalid |= mask;
        return Err(CONFLICT);
    }

    // drm-memory is the resident alias, never another contribution to residency.
    region.values[index] = value;
    Ok(())
}

fn engine(sample: &mut Sample, key: &[u8], bytes: &[u8]) -> Result<(), u16> {
    let name = name(key)?;
    let slot = sample
        .engines
        .iter()
        .position(|engine| engine.name == name)
        .or_else(|| {
            sample
                .engines
                .iter()
                .position(|engine| engine.name.is_empty())
        })
        .ok_or(ENGINE_LIMIT)?;
    let engine = &mut sample.engines[slot];
    let duplicate = !engine.name.is_empty();
    engine.name = name;
    let value = match scalar(bytes) {
        Ok((value, b"ns")) => value,
        result => {
            engine.invalid = true;
            return Err(result.err().unwrap_or(INVALID_VALUE));
        }
    };

    if duplicate && engine.value != value {
        engine.invalid = true;
        return Err(CONFLICT);
    }

    engine.value = value;
    Ok(())
}

pub(super) fn counters(bytes: &[u8]) -> Sample {
    let mut sample = Sample::default();

    for (key, value) in lines(bytes) {
        let result = if key.starts_with(b"drm-engine-capacity-") {
            Ok(())
        } else if let Some(engine_key) = key.strip_prefix(b"drm-engine-") {
            engine(&mut sample, engine_key, value)
        } else if let Some((index, region)) = category(key) {
            memory(&mut sample, region, index, value)
        } else {
            Ok(())
        };

        if let Err(flag) = result {
            sample.flags |= flag;
        }
    }

    sample
}
