use super::{IconKind, Path, polyline, rounded_rect};

pub(super) fn build(icon: IconKind, path: &mut Path) {
    use IconKind::*;

    match icon {
        Pointer => {
            polyline(path, &[(5., 3.5), (19., 12.5), (12., 13.5), (9., 20.5)]);
            path.close();
        }
        Crop => {
            polyline(path, &[(5., 2.), (5., 16.)]);
            path.quad_to(5., 19., 8., 19.);
            path.line_to(22., 19.);
            polyline(path, &[(2., 5.), (16., 5.)]);
            path.quad_to(19., 5., 19., 8.);
            path.line_to(19., 22.);
        }
        Rectangle => rounded_rect(path, 3., 5., 18., 14., 2.),
        Ellipse => {
            path.move_to(22., 12.);
            path.cubic_to(22., 16., 17.5, 19., 12., 19.);
            path.cubic_to(6.5, 19., 2., 16., 2., 12.);
            path.cubic_to(2., 8., 6.5, 5., 12., 5.);
            path.cubic_to(17.5, 5., 22., 8., 22., 12.);
            path.close();
        }
        ArrowUpRight => {
            polyline(path, &[(5., 19.), (19., 5.)]);
            polyline(path, &[(11., 5.), (19., 5.), (19., 13.)]);
        }
        Pen => {
            polyline(path, &[(4., 20.), (9., 19.), (20., 8.)]);
            path.quad_to(21.5, 6.5, 20., 5.);
            path.quad_to(18.5, 3.5, 17., 5.);
            path.line_to(6., 16.);
            path.close();
            polyline(path, &[(14., 8.), (17., 11.)]);
        }
        Highlighter => {
            polyline(
                path,
                &[(3., 14.), (13., 4.), (18., 9.), (8., 19.), (3., 19.)],
            );
            path.close();
            polyline(path, &[(9., 8.), (14., 13.)]);
            polyline(path, &[(3., 22.), (15., 22.)]);
        }
        Text => {
            polyline(path, &[(4., 7.), (4., 4.), (20., 4.), (20., 7.)]);
            polyline(path, &[(12., 4.), (12., 20.)]);
            polyline(path, &[(9., 20.), (15., 20.)]);
        }
        Droplet => {
            path.move_to(12., 3.);
            path.cubic_to(10., 7., 5., 11., 5., 15.);
            path.cubic_to(5., 24., 19., 24., 19., 15.);
            path.cubic_to(19., 11., 14., 7., 12., 3.);
            path.close();
            path.move_to(8., 15.);
            path.quad_to(8., 19., 12., 19.);
        }
        Pixelate => {
            for (x, y) in [(4., 4.), (14., 4.), (4., 14.), (14., 14.)] {
                rounded_rect(path, x, y, 6., 6., 0.5);
            }
        }
        Undo | Redo => {
            let x = |x: f32| if icon == Undo { x } else { 24. - x };
            polyline(path, &[(x(8.5), 5.5), (x(3.5), 10.5), (x(8.5), 15.5)]);
            polyline(path, &[(x(3.5), 10.5), (x(14.5), 10.5)]);
            path.quad_to(x(20.5), 10.5, x(20.5), 16.5);
            path.line_to(x(20.5), 18.5);
        }
        Save => {
            polyline(
                path,
                &[(4., 4.), (17., 4.), (20., 7.), (20., 20.), (4., 20.)],
            );
            path.close();
            polyline(path, &[(8., 4.), (8., 10.), (15., 10.), (15., 4.)]);
            polyline(path, &[(8., 20.), (8., 14.), (16., 14.), (16., 20.)]);
        }
        _ => unreachable!("editing icon"),
    }
}
