use crate::{Font, Read, variation::fixed};
#[derive(Clone, Copy, Default)]
pub(crate) struct Point {
    pub x: f32,
    pub y: f32,
    pub on: bool,
}

#[derive(Default)]
pub(crate) struct Outline {
    pub points: Vec<Point>,
    pub ends: Vec<usize>,
}

impl Font {
    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "quality backlog: simplify branches"
    )]
    pub(crate) fn outline(
        &self,
        id: u16,
        coords: &[f32],
        depth: u8,
        budget: &mut usize,
    ) -> Option<Outline> {
        if depth > 20 || *budget == 0 || id >= self.count {
            return None;
        }
        *budget -= 1;
        let loca = self.table(b"loca")?;
        let long = self.table(b"head")?.i16(50)? != 0;
        let offset = |i: usize| {
            if long {
                loca.u32(i * 4).map(|value| value as usize)
            } else {
                loca.u16(i * 2).map(|value| value as usize * 2)
            }
        };
        let data = self
            .table(b"glyf")?
            .get(offset(id as usize)?..offset(id as usize + 1)?)?;
        if data.is_empty() {
            return Some(Outline::default());
        }
        let contours = data.i16(0)?;
        if contours >= 0 {
            let mut shape = simple(data, contours as usize)?;
            self.vary(id, coords, &mut shape.points, &shape.ends)?;
            return Some(shape);
        }
        let mut at = 10;
        let mut parts = Vec::new();
        let mut shifts = Vec::new();
        loop {
            let flags = data.u16(at)?;
            let child = data.u16(at + 2)?;
            at += 4;
            let offset_args = flags & 2 != 0;
            let arguments = if flags & 1 != 0 {
                at += 4;
                (data.u16(at - 4)?, data.u16(at - 2)?)
            } else {
                at += 2;
                (*data.get(at - 2)? as u16, *data.get(at - 1)? as u16)
            };
            let signed = |value: u16| {
                if flags & 1 != 0 {
                    value as i16 as f32
                } else {
                    value as i8 as f32
                }
            };
            let (mut xx, mut xy_scale, mut yx_scale, mut yy) = (1., 0., 0., 1.);
            if flags & 8 != 0 {
                xx = fixed(data, at)?;
                yy = xx;
                at += 2
            } else if flags & 64 != 0 {
                xx = fixed(data, at)?;
                yy = fixed(data, at + 2)?;
                at += 4
            } else if flags & 128 != 0 {
                xx = fixed(data, at)?;
                xy_scale = fixed(data, at + 2)?;
                yx_scale = fixed(data, at + 4)?;
                yy = fixed(data, at + 6)?;
                at += 8
            }
            let (mut x, mut y) = if offset_args {
                (signed(arguments.0), signed(arguments.1))
            } else {
                (0., 0.)
            };
            if flags & 0x800 != 0 {
                (x, y) = (xx * x + yx_scale * y, xy_scale * x + yy * y)
            }
            shifts.push(Point { x, y, on: true });
            parts.push((
                child,
                xx,
                xy_scale,
                yx_scale,
                yy,
                (!offset_args).then_some(arguments),
            ));
            if flags & 32 == 0 {
                break;
            }
        }
        // Composite tuples vary component translations before child outlines are joined.
        self.vary(id, coords, &mut shifts, &[])?;
        let mut out = Outline::default();
        for ((child, xx, xy_scale, yx_scale, yy, anchor), shift) in parts.into_iter().zip(shifts) {
            let sub = self.outline(child, coords, depth + 1, budget)?;
            let (mut dx, mut dy) = (shift.x, shift.y);
            if let Some((parent, child)) = anchor {
                let point = out.points.get(parent as usize)?;
                let anchor_point = sub.points.get(child as usize)?;
                dx += point.x - (xx * anchor_point.x + yx_scale * anchor_point.y);
                dy += point.y - (xy_scale * anchor_point.x + yy * anchor_point.y);
            }
            let base = out.points.len();
            if base + sub.points.len() > 131072 {
                return None;
            }
            out.ends.extend(sub.ends.iter().map(|end| base + end));
            out.points.extend(sub.points.iter().map(|point| Point {
                x: xx * point.x + yx_scale * point.y + dx,
                y: xy_scale * point.x + yy * point.y + dy,
                on: point.on,
            }));
        }
        Some(out)
    }
}

fn simple(data: &[u8], contours: usize) -> Option<Outline> {
    let ends = (0..contours)
        .map(|i| Some(data.u16(10 + i * 2)? as usize))
        .collect::<Option<Vec<_>>>()?;
    if ends.windows(2).any(|point| point[0] >= point[1]) {
        return None;
    }
    let count = ends.last().map_or(0, |value| value + 1);
    let mut at = 12 + contours * 2 + data.u16(10 + contours * 2)? as usize;
    let mut flags = Vec::with_capacity(count);
    while flags.len() < count {
        let flag = *data.get(at)?;
        at += 1;
        let repeat = if flag & 8 != 0 {
            at += 1;
            *data.get(at - 1)? as usize
        } else {
            0
        };
        if flags.len() + repeat + 1 > count {
            return None;
        }
        flags.extend(std::iter::repeat_n(flag, repeat + 1));
    }
    let mut points = vec![Point::default(); count];
    for axis in 0..2 {
        let mut value = 0i32;
        for (&flag, point) in flags.iter().zip(&mut points) {
            let same = flag & (16 << axis) != 0;
            let step = if flag & (2 << axis) != 0 {
                let magnitude = *data.get(at)? as i32;
                at += 1;
                if same { magnitude } else { -magnitude }
            } else if same {
                0
            } else {
                at += 2;
                data.i16(at - 2)? as i32
            };
            value = value.checked_add(step)?;
            if axis == 0 {
                point.x = value as f32
            } else {
                point.y = value as f32
            }
            point.on = flag & 1 != 0;
        }
    }
    Some(Outline { points, ends })
}
