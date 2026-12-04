//! Basic shapes and paths as outlines.

use crate::{
    geometry::{Bounds, Builder, Geometry},
    pathdata,
    scanner::{length, numbers},
    transform::Matrix,
    xml::Element,
};

/// Builds the outline of a shape element under `matrix`; `None` for other elements.
pub fn outline(element: &Element, matrix: Matrix) -> Option<Geometry> {
    let mut builder = Builder::new(matrix);
    let value = |name: &str| element.attribute(name).and_then(length).unwrap_or(0.);

    match element.name.as_str() {
        "path" => pathdata::parse(element.attribute("d")?, &mut builder),
        "rect" => rectangle(element, &mut builder)?,
        "circle" => {
            let radius = value("r");
            builder.ellipse(value("cx"), value("cy"), radius, radius);
        }
        "ellipse" => builder.ellipse(value("cx"), value("cy"), value("rx"), value("ry")),
        "line" => {
            builder.move_to(value("x1"), value("y1"));
            builder.line_to(value("x2"), value("y2"));
        }
        "polygon" | "polyline" => polygon(element, &mut builder)?,
        _ => return None,
    }

    Some(builder.finish())
}

fn rectangle(element: &Element, builder: &mut Builder) -> Option<()> {
    let value = |name: &str| element.attribute(name).and_then(length);
    let width = value("width")?;
    let height = value("height")?;

    if width <= 0. || height <= 0. {
        return None;
    }

    // A missing radius copies the other; a missing pair means square corners.
    let (rx, ry) = match (value("rx"), value("ry")) {
        (Some(rx), Some(ry)) => (rx, ry),
        (Some(radius), None) | (None, Some(radius)) => (radius, radius),
        (None, None) => (0., 0.),
    };

    let rect = Bounds {
        x: value("x").unwrap_or(0.),
        y: value("y").unwrap_or(0.),
        width,
        height,
    };

    builder.rounded_rect(rect, rx.max(0.), ry.max(0.));

    Some(())
}

fn polygon(element: &Element, builder: &mut Builder) -> Option<()> {
    let coordinates = numbers(element.attribute("points")?);
    let (pairs, _) = coordinates.as_chunks::<2>();
    let (first, rest) = pairs.split_first()?;
    builder.move_to(first[0], first[1]);

    for point in rest {
        builder.line_to(point[0], point[1]);
    }

    if element.name == "polygon" {
        builder.close();
    }

    Some(())
}
