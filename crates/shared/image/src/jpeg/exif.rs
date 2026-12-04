pub(super) fn orientation(segment: &[u8]) -> Option<u8> {
    let s = segment.strip_prefix(b"Exif\0\0")?;
    let le = match s.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = |i: usize| {
        let v = s.get(i..)?.get(..2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        })
    };
    let long = |i: usize| {
        let v = s.get(i..)?.get(..4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        })
    };
    if short(2)? != 42 {
        return None;
    }
    let i = usize::try_from(long(4)?).ok()?;
    for j in 0..usize::from(short(i)?) {
        let p = i.checked_add(2 + 12 * j)?;
        if short(p)? == 274 && short(p + 2)? == 3 && long(p + 4)? == 1 {
            return u8::try_from(short(p + 8)?)
                .ok()
                .filter(|v| (1..=8).contains(v));
        }
    }
    None
}
