use crate::{
    Font, Read,
    outline::Point,
    variation::{fixed, region},
};

fn byte(data: &mut &[u8]) -> Option<u8> {
    let (first, rest) = data.split_first()?;
    *data = rest;
    Some(*first)
}

fn word(data: &mut &[u8]) -> Option<u16> {
    let value = data.u16(0)?;
    *data = data.get(2..)?;
    Some(value)
}

fn indices(data: &mut &[u8], limit: usize) -> Option<Vec<usize>> {
    let first = byte(data)?;
    let count = if first & 128 != 0 {
        ((first as usize & 127) << 8) | byte(data)? as usize
    } else {
        first as usize
    };
    let mut out = Vec::with_capacity(count);
    let mut point_index = 0;
    while out.len() < count {
        let control = byte(data)?;
        let len = (control & 127) as usize + 1;
        if out.len() + len > count {
            return None;
        }
        for _ in 0..len {
            point_index += if control & 128 != 0 {
                word(data)? as usize
            } else {
                byte(data)? as usize
            };
            if point_index >= limit {
                return None;
            }
            out.push(point_index)
        }
    }
    Some(out)
}

fn deltas(data: &mut &[u8], count: usize) -> Option<Vec<f32>> {
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let control = byte(data)?;
        let len = (control & 63) as usize + 1;
        if out.len() + len > count {
            return None;
        }
        for _ in 0..len {
            out.push(match control >> 6 {
                2 => 0.,
                1 => word(data)? as i16 as f32,
                0 => byte(data)? as i8 as f32,
                _ => {
                    let v = data.u32(0)? as i32;
                    *data = data.get(4..)?;
                    v as f32
                }
            })
        }
    }
    Some(out)
}
// Infer missing deltas on each closed contour from adjacent explicitly varied points.
fn interpolate(points: &[Point], delta: &mut [f32], ends: &[usize], x: bool) {
    let coord = |i: usize| if x { points[i].x } else { points[i].y };
    let mut start = 0;
    for &end in ends {
        if let Some(first) = (start..=end).find(|&i| delta[i].is_finite()) {
            let mut previous = first;
            for step in 1..=end - start + 1 {
                let next = start + (first - start + step) % (end - start + 1);
                if !delta[next].is_finite() {
                    continue;
                }
                let (mut a, mut b) = (previous, next);
                if coord(a) > coord(b) {
                    std::mem::swap(&mut a, &mut b)
                }
                let mut i = previous;
                loop {
                    i = if i == end { start } else { i + 1 };
                    if i == next {
                        break;
                    }
                    delta[i] = if coord(a) == coord(b) && delta[a] != delta[b] {
                        0.
                    } else if coord(i) <= coord(a) {
                        delta[a]
                    } else if coord(i) >= coord(b) {
                        delta[b]
                    } else {
                        delta[a]
                            + (coord(i) - coord(a)) / (coord(b) - coord(a)) * (delta[b] - delta[a])
                    };
                }
                previous = next;
            }
        }
        start = end + 1;
    }
}

impl Font {
    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "quality backlog: simplify branches"
    )]
    pub(crate) fn vary(
        &self,
        id: u16,
        coords: &[f32],
        points: &mut [Point],
        ends: &[usize],
    ) -> Option<()> {
        if coords.iter().all(|v| *v == 0.) {
            return Some(());
        }
        let Some(gvar) = self.table(b"gvar") else {
            return Some(());
        };
        let axes = gvar.u16(4)? as usize;
        if axes != coords.len() {
            return None;
        }
        let glyph_offset = |i| {
            if gvar.u16(14)? & 1 == 0 {
                Some(gvar.u16(20 + 2 * i)? as usize * 2)
            } else {
                Some(gvar.u32(20 + 4 * i)? as usize)
            }
        };
        let glyph_data = gvar
            .get(gvar.u32(16)? as usize..)?
            .get(glyph_offset(id as usize)?..glyph_offset(id as usize + 1)?)?;
        if glyph_data.is_empty() {
            return Some(());
        }
        let count = glyph_data.u16(0)?;
        let mut data = glyph_data.offset(2)?;
        let mut tuple_headers = glyph_data.get(4..)?;
        // Four trailing phantom points carry metrics and have no contour edges.
        let total = points.len() + 4;
        let shared = if count & 0x8000 != 0 {
            indices(&mut data, total)?
        } else {
            Vec::new()
        };
        let original = points.to_vec();
        for _ in 0..(count & 0xfff) {
            let bytes = word(&mut tuple_headers)? as usize;
            let flags = word(&mut tuple_headers)?;
            let (mut payload, rest) = data.split_at_checked(bytes)?;
            data = rest;
            let peak = if flags & 0x8000 != 0 {
                let (p, r) = tuple_headers.split_at_checked(2 * axes)?;
                tuple_headers = r;
                p
            } else {
                gvar.get(gvar.u32(8)? as usize + 2 * axes * (flags & 0xfff) as usize..)?
            };
            let intermediate = flags & 0x4000 != 0;
            let ranges = if intermediate {
                let (p, r) = tuple_headers.split_at_checked(4 * axes)?;
                tuple_headers = r;
                p
            } else {
                &[]
            };
            let mut gain = 1.;
            for (i, &v) in coords.iter().enumerate() {
                let p = fixed(peak, 2 * i)?;
                gain *= if intermediate {
                    region(v, fixed(ranges, 2 * i)?, p, fixed(ranges, 2 * (axes + i))?)
                } else if p == 0. {
                    1.
                } else if v * p <= 0. || v.abs() > p.abs() {
                    0.
                } else {
                    v / p
                };
            }
            if gain == 0. {
                continue;
            }
            let private;
            let list = if flags & 0x2000 != 0 {
                private = indices(&mut payload, total)?;
                &private
            } else {
                &shared
            };
            let count = if list.is_empty() { total } else { list.len() };
            for x in [true, false] {
                let packed = deltas(&mut payload, count)?;
                let changes = if list.is_empty() {
                    packed
                } else {
                    let mut full = vec![f32::NAN; points.len()];
                    for (&index, delta_value) in list.iter().zip(packed) {
                        if let Some(v) = full.get_mut(index) {
                            *v = delta_value
                        }
                    }
                    interpolate(&original, &mut full, ends, x);
                    full
                };
                for (p, delta_value) in points.iter_mut().zip(changes) {
                    if delta_value.is_finite() {
                        if x {
                            p.x += gain * delta_value
                        } else {
                            p.y += gain * delta_value
                        }
                    }
                }
            }
        }
        Some(())
    }
}
