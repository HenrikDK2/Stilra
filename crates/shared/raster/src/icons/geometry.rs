use super::IconKind::{self, *};
use crate::Path;
fn line(path: &mut Path, points: &[(f32, f32)]) {
    path.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        path.line_to(x, y);
    }
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn rect(path: &mut Path, x: f32, y: f32, w: f32, h: f32, r: f32) {
    path.rounded_rect(x, y, w, h, [r; 4]);
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "quality backlog: simplify branches"
)]
pub(super) fn build(kind: IconKind, outline: &mut Path, solid: &mut Path, dim: &mut Path) {
    match kind {
        Wifi(_) | WifiOff => {
            let level = if let Wifi(level) = kind { level } else { 0 };
            for (index, (x, y, top)) in [(8.7, 16., 13.4), (5.6, 12.6, 7.6), (2.6, 9.2, 2.)]
                .into_iter()
                .enumerate()
            {
                let path = if index < level as usize {
                    &mut *outline
                } else {
                    &mut *dim
                };
                path.move_to(x, y);
                path.quad_to(12., top, 24. - x, y);
            }
            solid.circle(12., 19.4, 1.1);
            if kind == WifiOff {
                line(outline, &[(3., 3.), (21., 21.)]);
            }
        }
        Ethernet | EthernetOff => {
            for (x, y) in [(9., 3.5), (3.5, 15.5), (14.5, 15.5)] {
                rect(outline, x, y, 6., 5., 1.3);
            }
            line(outline, &[(12., 8.5), (12., 12.)]);
            line(
                outline,
                &[(6.5, 15.5), (6.5, 12.), (17.5, 12.), (17.5, 15.5)],
            );
            if kind == EthernetOff {
                line(outline, &[(3., 3.), (21., 21.)]);
            }
        }
        Vpn => {
            line(outline, &[(12., 3.), (19., 5.8), (19., 11.2)]);
            outline.quad_to(19., 17.5, 12., 21.);
            outline.quad_to(5., 17.5, 5., 11.2);
            outline.line_to(5., 5.8);
            outline.close();
            line(outline, &[(9., 11.8), (11.2, 14.), (15.2, 10.)]);
        }
        Bluetooth => line(
            outline,
            &[
                (7., 7.5),
                (17., 16.5),
                (12., 21.),
                (12., 3.),
                (17., 7.5),
                (7., 16.5),
            ],
        ),
        VolumeMute | VolumeLow | VolumeHigh => {
            line(
                outline,
                &[
                    (4., 9.5),
                    (7.4, 9.5),
                    (12., 5.8),
                    (12., 18.2),
                    (7.4, 14.5),
                    (4., 14.5),
                ],
            );
            outline.close();
            if kind == VolumeMute {
                line(outline, &[(16., 10.), (20., 14.)]);
                line(outline, &[(16., 14.), (20., 10.)]);
            } else {
                outline.move_to(15.6, 9.2);
                outline.quad_to(18., 12., 15.6, 14.8);
                if kind == VolumeHigh {
                    outline.move_to(18.2, 6.6);
                    outline.quad_to(23., 12., 18.2, 17.4);
                }
            }
        }
        Brightness | Gear => {
            let gear = kind == Gear;
            outline.circle(12., 12., if gear { 5.8 } else { 3.6 });
            if gear {
                outline.circle(12., 12., 2.2);
            }
            for index in 0..8 {
                let (dy, dx) = (index as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let inner = if gear { 6. } else { 7.2 };
                line(
                    outline,
                    &[
                        (12. + dx * inner, 12. + dy * inner),
                        (12. + dx * 9., 12. + dy * 9.),
                    ],
                );
            }
        }
        Bell => {
            outline.move_to(6.2, 16.5);
            outline.line_to(6.2, 11.);
            outline.cubic_to(6.2, 3.3, 17.8, 3.3, 17.8, 11.);
            for (x, y) in [(17.8, 16.5), (19.4, 18.5), (4.6, 18.5)] {
                outline.line_to(x, y);
            }
            outline.close();
            outline.move_to(10., 20.5);
            outline.quad_to(12., 23., 14., 20.5);
        }
        Battery { level, charging } => {
            rect(outline, 2.8, 7.5, 16.4, 9., 2.4);
            line(outline, &[(21.6, 10.6), (21.6, 13.4)]);
            rect(solid, 5., 9.7, 12. * level.min(100) as f32 / 100., 4.6, 1.);
            if charging {
                // Extend the bolt above and below the charge bar.
                line(outline, &[(13., 4.5), (9., 11.5), (14., 11.5), (10., 19.5)]);
            }
        }
        Lock => {
            rect(outline, 6., 11., 12., 9., 2.);
            outline.move_to(8.8, 11.);
            outline.line_to(8.8, 8.4);
            outline.cubic_to(8.8, 4., 15.2, 4., 15.2, 8.4);
            outline.line_to(15.2, 11.);
        }
        Power => {
            line(outline, &[(12., 3.5), (12., 11.5)]);
            outline.move_to(7.2, 6.6);
            outline.cubic_to(-1., 15., 11., 26., 18., 17.);
            outline.quad_to(22., 11., 16.8, 6.6);
        }
        ChevronLeft => line(outline, &[(14.5, 6.5), (9., 12.), (14.5, 17.5)]),
        ChevronRight => line(outline, &[(9.5, 6.5), (15., 12.), (9.5, 17.5)]),
        ChevronDown => line(outline, &[(6.5, 9.5), (12., 15.), (17.5, 9.5)]),
        ChevronUp => line(outline, &[(6.5, 14.5), (12., 9.), (17.5, 14.5)]),
        Play | Previous | Next => {
            let right = kind != Previous;
            let (base, tip) = if right { (6., 17.) } else { (18., 8.) };
            line(solid, &[(base, 5.5), (tip, 12.), (base, 18.5)]);
            solid.close();
            if kind != Play {
                let x = if right { 19. } else { 5. };
                line(outline, &[(x, 6.), (x, 18.)]);
            }
        }
        Pause => {
            for x in [7., 13.6] {
                rect(solid, x, 5.5, 3.4, 13., 1.);
            }
        }
        Moon => {
            outline.move_to(19.5, 14.6);
            outline.cubic_to(12., 18., 6., 11.4, 9.4, 4.5);
            outline.cubic_to(-2., 8., 6., 28., 19.5, 14.6);
            outline.close();
        }
        DoNotDisturb => {
            outline.circle(12., 12., 8.2);
            line(outline, &[(8.2, 12.), (15.8, 12.)]);
        }
        Headphones => {
            outline.move_to(4.5, 16.);
            outline.line_to(4.5, 12.);
            outline.cubic_to(4.5, 2., 19.5, 2., 19.5, 12.);
            outline.line_to(19.5, 16.);
            for x in [4., 16.] {
                rect(outline, x, 14., 4., 6., 1.6);
            }
        }
        Speaker => {
            rect(outline, 6., 3.5, 12., 17., 2.5);
            outline.circle(12., 14., 3.2);
            solid.circle(12., 7.6, 0.9);
        }
        Monitor => {
            rect(outline, 3., 4.5, 18., 12., 2.);
            line(outline, &[(9., 20.), (15., 20.)]);
            line(outline, &[(12., 16.5), (12., 20.)]);
        }
        GridLauncher => {
            for x in [6., 12., 18.] {
                for y in [6., 12., 18.] {
                    solid.circle(x, y, 1.7);
                }
            }
        }
        Tile => {
            rect(outline, 3.5, 4.5, 9., 15., 2.);
            for y in [4.5, 13.] {
                rect(outline, 14.5, y, 6., 6.5, 1.6);
            }
        }
        Floating => {
            rect(outline, 3., 4., 12., 11., 2.);
            rect(outline, 9., 10., 12., 10., 2.);
        }
        Expand | Collapse => {
            for mirror in [false, true] {
                let map = |v: f32| if mirror { 24. - v } else { v };
                let corner = if kind == Expand { 19.5 } else { 14. };
                let other = 33.5 - corner;
                line(
                    outline,
                    &[
                        (map(other), map(24. - corner)),
                        (map(corner), map(24. - corner)),
                        (map(corner), map(24. - other)),
                    ],
                );
                line(outline, &[(map(19.5), map(4.5)), (map(14.), map(10.))]);
            }
        }
        Check => line(outline, &[(5.5, 12.5), (9.7, 16.7), (18.5, 7.7)]),
        Plus => {
            line(outline, &[(5., 12.), (19., 12.)]);
            line(outline, &[(12., 5.), (12., 19.)]);
        }
    }
}
