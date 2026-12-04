//! Elliptical arcs converted to cubic Béziers (SVG implementation notes F.6).

use crate::geometry::Builder;
use std::f32::consts::{FRAC_PI_2, TAU};

/// One `A` command: radii, x-axis rotation in degrees, flags and end point.
pub struct Arc {
    pub radius_x: f32,
    pub radius_y: f32,
    pub rotation: f32,
    pub large: bool,
    pub sweep: bool,
    pub end: (f32, f32),
}

/// Ellipse center and angular extent found from the endpoint form.
struct Center {
    x: f32,
    y: f32,
    radius_x: f32,
    radius_y: f32,
    start_angle: f32,
    sweep_angle: f32,
}

pub fn arc_to(builder: &mut Builder, from: (f32, f32), arc: &Arc) {
    if from == arc.end {
        return;
    }

    if arc.radius_x == 0. || arc.radius_y == 0. {
        builder.line_to(arc.end.0, arc.end.1);

        return;
    }

    let center = find_center(from, arc);
    let (sin, cos) = arc.rotation.to_radians().sin_cos();
    let segments = (center.sweep_angle.abs() / FRAC_PI_2).ceil().max(1.);
    let step = center.sweep_angle / segments;
    let handle = 4. / 3. * (step / 4.).tan();

    let point = |angle: f32, offset: f32| {
        let (sine, cosine) = angle.sin_cos();
        let unit_x = cosine - offset * sine;
        let unit_y = sine + offset * cosine;
        let x = center.radius_x * unit_x;
        let y = center.radius_y * unit_y;

        (center.x + x * cos - y * sin, center.y + x * sin + y * cos)
    };

    for index in 0..segments as usize {
        let start = center.start_angle + step * index as f32;
        let end = start + step;
        builder.cubic_to(point(start, handle), point(end, -handle), point(end, 0.));
    }
}

fn find_center(from: (f32, f32), arc: &Arc) -> Center {
    let (sin, cos) = arc.rotation.to_radians().sin_cos();
    let half_width = (from.0 - arc.end.0) / 2.;
    let half_height = (from.1 - arc.end.1) / 2.;
    let x1 = cos * half_width + sin * half_height;
    let y1 = -sin * half_width + cos * half_height;

    let mut radius_x = arc.radius_x.abs();
    let mut radius_y = arc.radius_y.abs();
    let overflow = x1 * x1 / (radius_x * radius_x) + y1 * y1 / (radius_y * radius_y);

    if overflow > 1. {
        radius_x *= overflow.sqrt();
        radius_y *= overflow.sqrt();
    }

    let (rx2, ry2) = (radius_x * radius_x, radius_y * radius_y);
    let numerator = (rx2 * ry2 - rx2 * y1 * y1 - ry2 * x1 * x1).max(0.);
    let direction = if arc.large == arc.sweep { -1. } else { 1. };
    let coefficient = direction * (numerator / (rx2 * y1 * y1 + ry2 * x1 * x1)).sqrt();
    let center_x = coefficient * radius_x * y1 / radius_y;
    let center_y = -coefficient * radius_y * x1 / radius_x;

    let start = ((x1 - center_x) / radius_x, (y1 - center_y) / radius_y);
    let end = ((-x1 - center_x) / radius_x, (-y1 - center_y) / radius_y);
    let start_angle = start.1.atan2(start.0);
    let mut sweep_angle = end.1.atan2(end.0) - start_angle;

    if !arc.sweep && sweep_angle > 0. {
        sweep_angle -= TAU;
    } else if arc.sweep && sweep_angle < 0. {
        sweep_angle += TAU;
    }

    Center {
        x: cos * center_x - sin * center_y + (from.0 + arc.end.0) / 2.,
        y: sin * center_x + cos * center_y + (from.1 + arc.end.1) / 2.,
        radius_x,
        radius_y,
        start_angle,
        sweep_angle,
    }
}
