use super::{IconKind, polyline, rounded_rect};
use crate::Path;

pub(super) fn build(kind: IconKind, outline: &mut Path) {
    use IconKind::*;

    match kind {
        Archive => {
            rounded_rect(outline, 4., 7., 16., 14., 1.);
            polyline(outline, &[(4., 7.), (6., 3.), (18., 3.), (20., 7.)]);
            polyline(outline, &[(9., 11.), (15., 11.)]);
        }
        Bookmark => {
            polyline(
                outline,
                &[
                    (7., 3.),
                    (17., 3.),
                    (17., 21.),
                    (12., 17.),
                    (7., 21.),
                    (7., 3.),
                ],
            );
        }
        Clipboard => {
            polyline(
                outline,
                &[
                    (9., 5.),
                    (5., 5.),
                    (5., 21.),
                    (19., 21.),
                    (19., 5.),
                    (15., 5.),
                ],
            );
            rounded_rect(outline, 9., 3., 6., 4., 1.);
            polyline(outline, &[(8., 13.), (16., 13.)]);
            polyline(outline, &[(8., 17.), (14., 17.)]);
        }
        Copy => {
            rounded_rect(outline, 8., 8., 12., 13., 1.);
            polyline(
                outline,
                &[(16., 5.), (16., 3.), (4., 3.), (4., 16.), (5., 16.)],
            );
        }
        Cut => {
            outline.circle(6., 7., 3.);
            outline.circle(6., 17., 3.);
            polyline(outline, &[(8.5, 8.5), (20., 19.)]);
            polyline(outline, &[(8.5, 15.5), (20., 5.)]);
        }
        Edit => {
            polyline(
                outline,
                &[
                    (4., 20.),
                    (5., 15.),
                    (17., 3.),
                    (21., 7.),
                    (9., 19.),
                    (4., 20.),
                ],
            );
            polyline(outline, &[(14.5, 5.5), (18.5, 9.5)]);
        }
        Keyboard => {
            rounded_rect(outline, 3., 6., 18., 12., 1.);

            for x in [6., 10., 14., 18.] {
                polyline(outline, &[(x, 10.), (x + 0.4, 10.)]);
            }

            polyline(outline, &[(8., 14.), (16., 14.)]);
        }
        NewFolder => {
            polyline(
                outline,
                &[
                    (3., 20.),
                    (3., 5.),
                    (10., 5.),
                    (13., 8.),
                    (21., 8.),
                    (21., 20.),
                    (3., 20.),
                ],
            );
            plus_at(outline, 12., 14.);
        }
        _ => build_window(kind, outline),
    }
}

fn build_window(kind: IconKind, outline: &mut Path) {
    use IconKind::*;

    match kind {
        NewWindow | Window | WindowMinimize | Terminal => {
            rounded_rect(outline, 3., 5., 18., 14., 1.);

            match kind {
                Terminal => {
                    polyline(outline, &[(7., 9.), (10., 12.), (7., 15.)]);
                    polyline(outline, &[(13., 15.), (17., 15.)]);
                }
                _ => {
                    polyline(outline, &[(3., 9.), (21., 9.)]);

                    if kind == NewWindow {
                        plus_at(outline, 12., 14.);
                    } else if kind == WindowMinimize {
                        polyline(outline, &[(8., 14.), (16., 14.)]);
                    }
                }
            }
        }
        Pin => {
            polyline(
                outline,
                &[
                    (8., 3.),
                    (16., 3.),
                    (15., 10.),
                    (18., 14.),
                    (6., 14.),
                    (9., 10.),
                    (8., 3.),
                ],
            );
            polyline(outline, &[(12., 14.), (12., 21.)]);
        }
        Properties => {
            outline.circle(12., 12., 9.);
            polyline(outline, &[(12., 10.), (12., 16.)]);
            polyline(outline, &[(12., 7.), (12., 7.4)]);
        }
        Run => {
            polyline(outline, &[(7., 4.), (20., 12.), (7., 20.), (7., 4.)]);
        }
        Sort => {
            polyline(outline, &[(7., 4.), (7., 20.), (3., 16.)]);
            polyline(outline, &[(7., 20.), (11., 16.)]);

            for (y, right) in [(5., 21.), (9., 18.), (13., 15.)] {
                polyline(outline, &[(12., y), (right, y)]);
            }
        }
        _ => unreachable!("not a menu icon"),
    }
}

fn plus_at(outline: &mut Path, x: f32, y: f32) {
    polyline(outline, &[(x - 3., y), (x + 3., y)]);
    polyline(outline, &[(x, y - 3.), (x, y + 3.)]);
}
