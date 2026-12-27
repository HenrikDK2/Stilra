mod composite;

use crate::{Font, Read};

/// Deepest composite nesting followed before a glyph is rejected.
const MAX_COMPONENT_DEPTH: u8 = 20;

/// Byte offset of `indexToLocFormat` in the `head` table.
const HEAD_INDEX_TO_LOC_FORMAT: usize = 50;

// Simple glyph flags.
const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME_OR_POSITIVE: u8 = 0x10;
const Y_SAME_OR_POSITIVE: u8 = 0x20;

#[derive(Clone, Copy, Default)]
pub(crate) struct Point {
    pub x: f32,
    pub y: f32,
    /// On-curve point; off-curve points are quadratic control points.
    pub on: bool,
}

/// Glyph points in font units with the index of each contour's last point.
///
/// `ends` is strictly increasing and every end indexes into `points`.
#[derive(Default)]
pub(crate) struct Outline {
    pub points: Vec<Point>,
    pub ends: Vec<usize>,
}

/// One coordinate axis of a point.
#[derive(Clone, Copy)]
pub(crate) enum Axis {
    X,
    Y,
}

impl Axis {
    #[inline]
    pub(crate) fn coordinate(self, point: &Point) -> f32 {
        match self {
            Self::X => point.x,
            Self::Y => point.y,
        }
    }

    #[inline]
    pub(crate) fn coordinate_mut(self, point: &mut Point) -> &mut f32 {
        match self {
            Self::X => &mut point.x,
            Self::Y => &mut point.y,
        }
    }

    #[inline]
    fn short_flag(self) -> u8 {
        match self {
            Self::X => X_SHORT,
            Self::Y => Y_SHORT,
        }
    }

    #[inline]
    fn same_or_positive_flag(self) -> u8 {
        match self {
            Self::X => X_SAME_OR_POSITIVE,
            Self::Y => Y_SAME_OR_POSITIVE,
        }
    }
}

impl Font {
    /// Outline of a glyph at the given variation coordinates, with composites
    /// resolved. `budget` limits the total glyph records visited.
    pub(crate) fn outline(
        &self,
        id: u16,
        coords: &[f32],
        depth: u8,
        budget: &mut usize,
    ) -> Option<Outline> {
        if depth > MAX_COMPONENT_DEPTH || *budget == 0 || id >= self.inner.count {
            return None;
        }

        *budget -= 1;

        let data = self.glyph_data(id)?;

        if data.is_empty() {
            return Some(Outline::default());
        }

        let contours = data.i16(0)?;

        if contours >= 0 {
            let mut shape = simple(data, contours as usize)?;
            self.vary(id, coords, &mut shape.points, &shape.ends)?;
            return Some(shape);
        }

        self.composite(id, data, coords, depth, budget)
    }

    /// The `glyf` record of a glyph, located through `loca`.
    fn glyph_data(&self, id: u16) -> Option<&[u8]> {
        let loca = self.table(b"loca")?;
        let long = self.table(b"head")?.i16(HEAD_INDEX_TO_LOC_FORMAT)? != 0;
        let offset = |index: usize| {
            if long {
                loca.u32(index * 4).map(|value| value as usize)
            } else {
                loca.u16(index * 2).map(|value| value as usize * 2)
            }
        };

        let start = offset(id as usize)?;
        let end = offset(id as usize + 1)?;

        self.table(b"glyf")?.get(start..end)
    }
}

/// Parse a simple glyph with `contours` contours.
fn simple(data: &[u8], contours: usize) -> Option<Outline> {
    let ends = (0..contours)
        .map(|index| Some(data.u16(10 + index * 2)? as usize))
        .collect::<Option<Vec<_>>>()?;

    if ends.windows(2).any(|pair| pair[0] >= pair[1]) {
        return None;
    }

    // Flags follow the end points and the instruction bytes.
    let count = ends.last().map_or(0, |last| last + 1);
    let instruction_length = data.u16(10 + contours * 2)? as usize;
    let mut at = 12 + contours * 2 + instruction_length;
    let flags = read_flags(data, &mut at, count)?;

    let mut points = vec![Point::default(); count];

    for axis in [Axis::X, Axis::Y] {
        read_coordinates(data, &mut at, &flags, &mut points, axis)?;
    }

    Some(Outline { points, ends })
}

/// Expand `count` run-length encoded point flags.
fn read_flags(data: &[u8], at: &mut usize, count: usize) -> Option<Vec<u8>> {
    let mut flags = Vec::with_capacity(count);

    while flags.len() < count {
        let flag = *data.get(*at)?;
        *at += 1;

        let repeat = if flag & REPEAT != 0 {
            *at += 1;
            *data.get(*at - 1)? as usize
        } else {
            0
        };

        if flags.len() + repeat + 1 > count {
            return None;
        }

        flags.extend(std::iter::repeat_n(flag, repeat + 1));
    }

    Some(flags)
}

/// Decode one axis of delta-encoded coordinates into `points`.
fn read_coordinates(
    data: &[u8],
    at: &mut usize,
    flags: &[u8],
    points: &mut [Point],
    axis: Axis,
) -> Option<()> {
    let mut value = 0i32;

    for (&flag, point) in flags.iter().zip(points) {
        let step = read_coordinate_step(data, at, flag, axis)?;
        value = value.checked_add(step)?;
        *axis.coordinate_mut(point) = value as f32;
        point.on = flag & ON_CURVE != 0;
    }

    Some(())
}

/// One coordinate delta: a signed byte, zero for a repeated value, or a word.
#[inline]
fn read_coordinate_step(data: &[u8], at: &mut usize, flag: u8, axis: Axis) -> Option<i32> {
    let same_or_positive = flag & axis.same_or_positive_flag() != 0;

    if flag & axis.short_flag() != 0 {
        let magnitude = *data.get(*at)? as i32;
        *at += 1;
        return Some(if same_or_positive {
            magnitude
        } else {
            -magnitude
        });
    }

    if same_or_positive {
        return Some(0);
    }

    let delta = data.i16(*at)? as i32;
    *at += 2;

    Some(delta)
}

#[test]
fn variable_outline_and_accent_follow_reference_points() {
    // FreeType 2.14.3 FT_LOAD_NO_SCALE on the fixture, width 100.
    let font = Font::parse(include_bytes!("../tests/fixtures/NotoSans.ttf").as_slice()).unwrap();
    let mut warm = crate::GlyphCache::new(8);
    for (weight, a, accent) in [
        (400, (459., 221.), 433.),
        (700, (472., 168.), 504.),
        (900, (480., 134.), 548.),
        (400, (459., 221.), 433.),
    ] {
        let face = crate::Face::new(&font, 64., weight, false).unwrap();
        for (ch, index, x, y) in [('A', 1, a.0, a.1), ('é', 44, accent, 766.)] {
            let id = font.glyph(ch).unwrap();
            assert_eq!(font.glyph_data(id).unwrap().i16(0).unwrap() < 0, ch == 'é');
            let outline = font.outline(id, &face.coords, 0, &mut 4096).unwrap();
            let point = outline.points[index];
            assert!(
                (point.x - x).abs() <= 1. && (point.y - y).abs() <= 1.,
                "{ch} {weight}: {},{}",
                point.x,
                point.y
            );
            let mut cold = crate::GlyphCache::new(1);
            let expected = cold.get(&face, id, 0, false).unwrap();
            let hit = warm.get(&face, id, 0, false).unwrap();
            assert_eq!(
                (hit.left, hit.top, &hit.mask.pixels),
                (expected.left, expected.top, &expected.mask.pixels)
            );
        }
    }
}
