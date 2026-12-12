//! Linear and radial gradients as per-pixel shaders.

use crate::{
    color::{self, Rgba},
    css,
    document::{Document, is_gradient},
    geometry::Bounds,
    pixmap::Source,
    style,
    transform::{self, Matrix},
    xml::Element,
};

/// Entries in the precomputed color ramp.
const RAMP_LENGTH: usize = 256;
/// `href` chains longer than this are treated as cycles.
const MAX_CHAIN: usize = 8;

#[derive(Clone, Copy)]
enum Shape {
    Linear {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    Radial {
        cx: f32,
        cy: f32,
        radius: f32,
        fx: f32,
        fy: f32,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Spread {
    Pad,
    Reflect,
    Repeat,
}

struct Stop {
    offset: f32,
    color: Rgba,
}

/// A gradient ready to color device pixels.
pub struct Shader {
    shape: Shape,
    spread: Spread,
    /// Device to gradient space.
    inverse: Matrix,
    ramp: Vec<u32>,
}

/// Builds the paint for `url(#id)`, or `None` when the gradient is missing or empty.
pub fn paint(
    document: &Document,
    id: &str,
    matrix: Matrix,
    bounds: Bounds,
    opacity: f32,
) -> Option<Source> {
    let chain = chain(document, id);
    let first = *chain.first()?;
    let stops = stops(document, &chain);

    match stops.as_slice() {
        [] => return None,
        [only] => return Some(Source::Solid(only.color.premultiplied(opacity))),
        _ => {}
    }

    let bounding_box = attribute(&chain, "gradientUnits") != Some("userSpaceOnUse");
    let shape = shape(document, first, &chain, bounding_box)?;
    let local = attribute(&chain, "gradientTransform")
        .and_then(transform::parse)
        .unwrap_or(Matrix::IDENTITY);
    let space = if bounding_box {
        let (w, h) = (bounds.width.max(1e-6), bounds.height.max(1e-6));
        Matrix::new(w, 0., 0., h, bounds.x, bounds.y)
    } else {
        Matrix::IDENTITY
    };

    let inverse = matrix.then_after(space).then_after(local).invert()?;

    let spread = match attribute(&chain, "spreadMethod") {
        Some("reflect") => Spread::Reflect,
        Some("repeat") => Spread::Repeat,
        _ => Spread::Pad,
    };

    Some(Source::Shader(Shader {
        shape,
        spread,
        inverse,
        ramp: ramp(&stops, opacity),
    }))
}

/// The gradient and the gradients it inherits from through `href`.
fn chain<'a>(document: &Document<'a>, id: &str) -> Vec<&'a Element> {
    let mut chain = Vec::new();
    let mut next = document.find(id);

    while let Some(element) = next {
        if chain.len() >= MAX_CHAIN || !is_gradient(element) {
            break;
        }

        chain.push(element);
        next = element.reference().and_then(|id| document.find(id));
    }

    chain
}

/// First definition of `name` along the inheritance chain.
fn attribute<'a>(chain: &[&'a Element], name: &str) -> Option<&'a str> {
    chain.iter().find_map(|element| element.attribute(name))
}

/// A coordinate that may be a percentage of `unit`.
fn coordinate(value: Option<&str>, default: f32, unit: f32) -> f32 {
    let Some(text) = value.map(str::trim) else {
        return default;
    };

    let parsed = match text.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f32>().ok().map(|p| p / 100. * unit),
        None => text.trim_end_matches("px").parse().ok(),
    };

    parsed
        .filter(|number| number.is_finite())
        .unwrap_or(default)
}

fn shape(
    document: &Document,
    first: &Element,
    chain: &[&Element],
    bounding_box: bool,
) -> Option<Shape> {
    let (width, height) = if bounding_box {
        (1., 1.)
    } else {
        document.viewport
    };
    let reach = (width * width / 2. + height * height / 2.).sqrt();
    let read =
        |name: &str, default: f32, unit: f32| coordinate(attribute(chain, name), default, unit);

    if first.name == "linearGradient" {
        return Some(Shape::Linear {
            x1: read("x1", 0., width),
            y1: read("y1", 0., height),
            x2: read("x2", width, width),
            y2: read("y2", 0., height),
        });
    }

    let cx = read("cx", width / 2., width);
    let cy = read("cy", height / 2., height);

    Some(Shape::Radial {
        cx,
        cy,
        radius: read("r", reach / 2., reach),
        fx: read("fx", cx, width),
        fy: read("fy", cy, height),
    })
}

fn stops(document: &Document, chain: &[&Element]) -> Vec<Stop> {
    let Some(source) = chain
        .iter()
        .find(|element| element.elements().any(|child| child.name == "stop"))
    else {
        return Vec::new();
    };

    let mut stops: Vec<Stop> = Vec::new();

    for element in source.elements().filter(|child| child.name == "stop") {
        let floor = stops.last().map_or(0., |stop| stop.offset);
        let offset = coordinate(element.attribute("offset"), 0., 1.).clamp(floor, 1.);
        stops.push(Stop {
            offset,
            color: stop_color(document, source, element),
        });
    }

    stops
}

fn stop_color(document: &Document, source: &Element, element: &Element) -> Rgba {
    let mut current = None;
    let mut color = Some(Rgba::BLACK);
    let mut opacity = 1.;
    let attributes = element.attributes.iter().cloned();
    let inline = element
        .attribute("style")
        .map(css::declarations)
        .unwrap_or_default();

    for (name, value) in attributes
        .chain(document.sheet.matching(element))
        .chain(inline)
    {
        match name.as_str() {
            "color" => current = color::parse(&value).or(current),
            "stop-color" if value.trim().eq_ignore_ascii_case("currentColor") => color = None,
            "stop-color" => color = color::parse(&value).or(color),
            "stop-opacity" => opacity = style::opacity(&value).unwrap_or(opacity),
            _ => {}
        }
    }

    let mut color = color
        .or(current)
        .unwrap_or_else(|| document.gradient_color(source));
    color.alpha = (f32::from(color.alpha) * opacity).round() as u8;

    color
}

/// Premultiplied colors sampled evenly over offsets 0 to 1.
fn ramp(stops: &[Stop], opacity: f32) -> Vec<u32> {
    (0..RAMP_LENGTH)
        .map(|index| {
            let offset = index as f32 / (RAMP_LENGTH - 1) as f32;

            interpolate(stops, offset).premultiplied(opacity)
        })
        .collect()
}

fn interpolate(stops: &[Stop], offset: f32) -> Rgba {
    let after = stops.iter().position(|stop| stop.offset > offset);

    let Some(after) = after else {
        return stops[stops.len() - 1].color;
    };

    if after == 0 {
        return stops[0].color;
    }

    let (from, to) = (&stops[after - 1], &stops[after]);
    let span = to.offset - from.offset;

    let weight = if span > 0. {
        (offset - from.offset) / span
    } else {
        1.
    };

    from.color.lerp(to.color, weight)
}

impl Shader {
    /// Premultiplied color at the center of device pixel `(x, y)`.
    pub fn color_at(&self, x: usize, y: usize) -> u32 {
        let (gx, gy) = self.inverse.apply(x as f32 + 0.5, y as f32 + 0.5);

        let position = match self.shape {
            Shape::Linear { x1, y1, x2, y2 } => linear_position(gx, gy, (x1, y1), (x2, y2)),
            Shape::Radial {
                cx,
                cy,
                radius,
                fx,
                fy,
            } => radial_position((gx, gy), (cx, cy, radius), (fx, fy)),
        };

        let offset = self.spread(position);

        self.ramp[(offset * (RAMP_LENGTH - 1) as f32).round() as usize]
    }

    fn spread(&self, position: f32) -> f32 {
        match self.spread {
            Spread::Pad => position.clamp(0., 1.),
            Spread::Repeat => position - position.floor(),
            Spread::Reflect => {
                let wrapped = position.rem_euclid(2.);

                if wrapped > 1. { 2. - wrapped } else { wrapped }
            }
        }
    }
}

fn linear_position(x: f32, y: f32, start: (f32, f32), end: (f32, f32)) -> f32 {
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let length_squared = dx * dx + dy * dy;

    if length_squared == 0. {
        return 1.;
    }

    ((x - start.0) * dx + (y - start.1) * dy) / length_squared
}

/// Position along the ray from the focal point through `point` to the circle.
fn radial_position(point: (f32, f32), circle: (f32, f32, f32), focus: (f32, f32)) -> f32 {
    let (center_x, center_y, radius) = circle;

    if radius <= 0. {
        return 1.;
    }

    let mut offset_x = focus.0 - center_x;
    let mut offset_y = focus.1 - center_y;
    let distance = (offset_x * offset_x + offset_y * offset_y).sqrt();

    // A focal point on or outside the circle is pulled just inside it.
    if distance > radius * 0.999 {
        let shrink = radius * 0.999 / distance;
        offset_x *= shrink;
        offset_y *= shrink;
    }

    let ray_x = point.0 - (center_x + offset_x);
    let ray_y = point.1 - (center_y + offset_y);
    let ray_squared = ray_x * ray_x + ray_y * ray_y;

    if ray_squared < 1e-12 {
        return 0.;
    }

    // Solve |focus + s * ray - center| = radius for s; the position is 1 / s.
    let half_projection = offset_x * ray_x + offset_y * ray_y;
    let constant = offset_x * offset_x + offset_y * offset_y - radius * radius;
    let discriminant = (half_projection * half_projection - ray_squared * constant).max(0.);
    let scale = (-half_projection + discriminant.sqrt()) / ray_squared;

    1. / scale
}
