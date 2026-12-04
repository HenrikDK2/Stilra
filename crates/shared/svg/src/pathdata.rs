//! The `d` attribute: every SVG path command, absolute and relative.

use crate::{
    arc::{Arc, arc_to},
    geometry::Builder,
    scanner::Scanner,
};

/// Pen position and the state needed by smooth curve commands.
struct Pen {
    current: (f32, f32),
    start: (f32, f32),
    /// Second control point of the previous cubic, for `S`.
    cubic_control: Option<(f32, f32)>,
    /// Control point of the previous quadratic, for `T`.
    quad_control: Option<(f32, f32)>,
}

/// Appends the path in `data` to `builder`. Parsing stops at the first error, keeping
/// what came before, as the SVG error handling rules require.
pub fn parse(data: &str, builder: &mut Builder) {
    let mut scanner = Scanner::new(data);
    let mut pen = Pen {
        current: (0., 0.),
        start: (0., 0.),
        cubic_control: None,
        quad_control: None,
    };

    let mut command = None;

    while !scanner.at_end() {
        if let Some(byte) = scanner.peek().filter(u8::is_ascii_alphabetic) {
            scanner.advance();
            command = Some(byte);
        }

        let Some(letter) = command else { return };

        if letter == b'Z' || letter == b'z' {
            close(builder, &mut pen);

            // A number after Z without a new command is malformed.
            if scanner.at_end()
                || scanner
                    .peek()
                    .is_some_and(|byte| byte.is_ascii_alphabetic())
            {
                continue;
            }

            return;
        }

        if run(letter, &mut scanner, builder, &mut pen).is_none() {
            return;
        }

        // Further coordinate sets repeat the command; a repeated move draws lines.
        command = Some(match letter {
            b'M' => b'L',
            b'm' => b'l',
            other => other,
        });
    }
}

fn close(builder: &mut Builder, pen: &mut Pen) {
    builder.close();
    pen.current = pen.start;
    pen.cubic_control = None;
    pen.quad_control = None;
}

/// Reads one coordinate set for `letter`.
fn run(letter: u8, scanner: &mut Scanner, builder: &mut Builder, pen: &mut Pen) -> Option<()> {
    let relative = letter.is_ascii_lowercase();
    let origin = if relative { pen.current } else { (0., 0.) };
    let point = |scanner: &mut Scanner| -> Option<(f32, f32)> {
        Some((origin.0 + scanner.number()?, origin.1 + scanner.number()?))
    };

    let previous_cubic = pen.cubic_control.take();
    let previous_quad = pen.quad_control.take();

    match letter.to_ascii_uppercase() {
        b'M' => {
            let target = point(scanner)?;
            builder.move_to(target.0, target.1);
            pen.current = target;
            pen.start = target;
        }
        b'L' => line(builder, pen, point(scanner)?),
        b'H' => {
            let x = origin.0 + scanner.number()?;
            line(builder, pen, (x, pen.current.1));
        }
        b'V' => {
            let y = origin.1 + scanner.number()?;
            line(builder, pen, (pen.current.0, y));
        }
        b'C' => {
            let first = point(scanner)?;
            let second = point(scanner)?;
            cubic(builder, pen, first, second, point(scanner)?);
        }
        b'S' => {
            let second = point(scanner)?;
            let first = reflect(pen.current, previous_cubic);
            cubic(builder, pen, first, second, point(scanner)?);
        }
        b'Q' => {
            let control = point(scanner)?;
            quad(builder, pen, control, point(scanner)?);
        }
        b'T' => {
            let control = reflect(pen.current, previous_quad);
            quad(builder, pen, control, point(scanner)?);
        }
        b'A' => elliptical(scanner, builder, pen, origin)?,
        _ => return None,
    }

    Some(())
}

fn reflect(current: (f32, f32), control: Option<(f32, f32)>) -> (f32, f32) {
    match control {
        Some(control) => (2. * current.0 - control.0, 2. * current.1 - control.1),
        None => current,
    }
}

fn line(builder: &mut Builder, pen: &mut Pen, target: (f32, f32)) {
    builder.line_to(target.0, target.1);
    pen.current = target;
}

fn cubic(
    builder: &mut Builder,
    pen: &mut Pen,
    first: (f32, f32),
    second: (f32, f32),
    end: (f32, f32),
) {
    builder.cubic_to(first, second, end);
    pen.current = end;
    pen.cubic_control = Some(second);
}

fn quad(builder: &mut Builder, pen: &mut Pen, control: (f32, f32), end: (f32, f32)) {
    builder.quad_to(control, end);
    pen.current = end;
    pen.quad_control = Some(control);
}

fn elliptical(
    scanner: &mut Scanner,
    builder: &mut Builder,
    pen: &mut Pen,
    origin: (f32, f32),
) -> Option<()> {
    let radius_x = scanner.number()?;
    let radius_y = scanner.number()?;
    let rotation = scanner.number()?;
    let large = scanner.flag()?;
    let sweep = scanner.flag()?;
    let end = (origin.0 + scanner.number()?, origin.1 + scanner.number()?);
    let arc = Arc {
        radius_x,
        radius_y,
        rotation,
        large,
        sweep,
        end,
    };

    arc_to(builder, pen.current, &arc);
    pen.current = end;

    Some(())
}
