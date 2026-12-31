use super::Area;

/// Physical pixels of a `buffer` → `physical` downscale whose bilinear taps
/// all lie in buffer area `rect`; edges of the buffer clamp, so they count as
/// inside. None when no pixel qualifies.
pub fn inner(rect: Area, buffer: (u32, u32), physical: (u32, u32)) -> Option<Area> {
    let axis = |start: i32, len: u32, buffer: u32, physical: u32| {
        let scale = f64::from(buffer) / f64::from(physical);
        let end = i64::from(start) + i64::from(len);
        let first = if start <= 0 {
            0
        } else {
            ((f64::from(start) + 1.0) / scale - 0.5).ceil() as i64
        };
        let last = if end >= i64::from(buffer) {
            i64::from(physical)
        } else {
            ((end as f64 - 1.0) / scale - 0.5).ceil() as i64
        };
        let (first, last) = (first.max(0), last.min(i64::from(physical)));
        (last > first).then_some((first as i32, (last - first) as u32))
    };
    let (x, width) = axis(rect.x, rect.width, buffer.0, physical.0)?;
    let (y, height) = axis(rect.y, rect.height, buffer.1, physical.1)?;
    Some(Area {
        x,
        y,
        width,
        height,
    })
}
