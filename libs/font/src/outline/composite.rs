//! TrueType composite glyphs: component records, transforms and joining.

use super::{Outline, Point};
use crate::{Font, Read, variation::fixed};

/// Most points a composite outline may accumulate.
const MAX_OUTLINE_POINTS: usize = 131_072;

// Composite glyph component flags.
const ARGS_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_XY_VALUES: u16 = 0x0002;
const HAS_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const HAS_X_AND_Y_SCALE: u16 = 0x0040;
const HAS_TWO_BY_TWO: u16 = 0x0080;
const SCALED_COMPONENT_OFFSET: u16 = 0x0800;

/// Byte offset of the first component record in a composite glyph.
const COMPONENTS_START: usize = 10;

/// Linear part of a component transform: `x' = xx*x + yx*y`, `y' = xy*x + yy*y`.
#[derive(Clone, Copy)]
struct Transform {
    xx: f32,
    xy: f32,
    yx: f32,
    yy: f32,
}

impl Transform {
    const IDENTITY: Self = Self {
        xx: 1.,
        xy: 0.,
        yx: 0.,
        yy: 1.,
    };

    #[inline]
    fn apply(&self, point: Point) -> Point {
        Point {
            x: self.xx * point.x + self.yx * point.y,
            y: self.xy * point.x + self.yy * point.y,
            on: point.on,
        }
    }
}

/// Point indices aligning a component: its `child` point lands on the
/// already joined `parent` point.
struct Anchor {
    parent: u16,
    child: u16,
}

struct Component {
    glyph: u16,
    transform: Transform,
    anchor: Option<Anchor>,
}

/// Parsed composite components and their translations, index aligned.
///
/// Offsets stay separate so glyph variations can move them as points.
struct Components {
    parts: Vec<Component>,
    offsets: Vec<Point>,
}

impl Font {
    pub(super) fn composite(
        &self,
        id: u16,
        data: &[u8],
        coords: &[f32],
        depth: u8,
        budget: &mut usize,
    ) -> Option<Outline> {
        let Components { parts, mut offsets } = parse_components(data)?;

        // Composite tuples vary component translations before child outlines are joined.
        self.vary(id, coords, &mut offsets, &[])?;

        let mut out = Outline::default();

        for (component, offset) in parts.into_iter().zip(offsets) {
            let child = self.outline(component.glyph, coords, depth + 1, budget)?;
            append_component(&mut out, &child, &component, offset)?;
        }

        Some(out)
    }
}

/// Transform a child outline and append it to the joined outline.
fn append_component(
    out: &mut Outline,
    child: &Outline,
    component: &Component,
    offset: Point,
) -> Option<()> {
    let transform = component.transform;
    let mut dx = offset.x;
    let mut dy = offset.y;

    if let Some(anchor) = &component.anchor {
        let parent_point = out.points.get(anchor.parent as usize)?;
        let child_point = transform.apply(*child.points.get(anchor.child as usize)?);
        dx += parent_point.x - child_point.x;
        dy += parent_point.y - child_point.y;
    }

    let base = out.points.len();

    if base + child.points.len() > MAX_OUTLINE_POINTS {
        return None;
    }

    out.ends.extend(child.ends.iter().map(|end| base + end));
    out.points.extend(child.points.iter().map(|&point| {
        let moved = transform.apply(point);
        Point {
            x: moved.x + dx,
            y: moved.y + dy,
            on: point.on,
        }
    }));
    Some(())
}

fn parse_components(data: &[u8]) -> Option<Components> {
    let mut at = COMPONENTS_START;
    let mut parts = Vec::new();
    let mut offsets = Vec::new();

    loop {
        let flags = data.u16(at)?;
        let glyph = data.u16(at + 2)?;
        at += 4;

        let arguments = read_arguments(data, flags, &mut at)?;
        let transform = read_transform(data, flags, &mut at)?;

        // Arguments are either a translation or a pair of point indices.
        let is_offset = flags & ARGS_ARE_XY_VALUES != 0;
        let mut offset = Point {
            x: 0.,
            y: 0.,
            on: true,
        };

        if is_offset {
            offset.x = signed_argument(arguments[0], flags);
            offset.y = signed_argument(arguments[1], flags);
        }

        if flags & SCALED_COMPONENT_OFFSET != 0 {
            offset = transform.apply(offset);
        }

        let anchor = (!is_offset).then_some(Anchor {
            parent: arguments[0],
            child: arguments[1],
        });
        offsets.push(offset);
        parts.push(Component {
            glyph,
            transform,
            anchor,
        });

        if flags & MORE_COMPONENTS == 0 {
            break;
        }
    }

    Some(Components { parts, offsets })
}

/// The two raw component arguments, as words or bytes.
fn read_arguments(data: &[u8], flags: u16, at: &mut usize) -> Option<[u16; 2]> {
    if flags & ARGS_ARE_WORDS != 0 {
        let arguments = [data.u16(*at)?, data.u16(*at + 2)?];
        *at += 4;
        return Some(arguments);
    }

    let arguments = [*data.get(*at)? as u16, *data.get(*at + 1)? as u16];
    *at += 2;

    Some(arguments)
}

/// Interpret a raw argument as a signed word or byte.
fn signed_argument(value: u16, flags: u16) -> f32 {
    if flags & ARGS_ARE_WORDS != 0 {
        value as i16 as f32
    } else {
        value as i8 as f32
    }
}

fn read_transform(data: &[u8], flags: u16, at: &mut usize) -> Option<Transform> {
    let mut transform = Transform::IDENTITY;

    if flags & HAS_SCALE != 0 {
        transform.xx = fixed(data, *at)?;
        transform.yy = transform.xx;
        *at += 2
    } else if flags & HAS_X_AND_Y_SCALE != 0 {
        transform.xx = fixed(data, *at)?;
        transform.yy = fixed(data, *at + 2)?;
        *at += 4
    } else if flags & HAS_TWO_BY_TWO != 0 {
        transform.xx = fixed(data, *at)?;
        transform.xy = fixed(data, *at + 2)?;
        transform.yx = fixed(data, *at + 4)?;
        transform.yy = fixed(data, *at + 6)?;
        *at += 8
    }

    Some(transform)
}
