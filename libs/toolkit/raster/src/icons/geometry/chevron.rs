use super::{CENTER, IconKind, Path, polyline};

impl IconKind {
    /// Turn from right to down as a branch opens.
    pub fn tree_chevron(open: f32) -> Self {
        Self::turn(90. * (1. - open))
    }

    /// Turn from down through right to up as a detail section opens.
    pub fn disclosure_chevron(open: f32) -> Self {
        Self::turn(180. * open)
    }

    fn turn(angle: f32) -> Self {
        match angle.clamp(0., 180.).round() as u8 {
            0 => Self::ChevronDown,
            90 => Self::ChevronRight,
            180 => Self::ChevronUp,
            degrees => Self::ChevronTurn(degrees),
        }
    }
}

pub(super) fn draw(path: &mut Path, degrees: u8) {
    let (sin, cos) = f32::from(degrees).to_radians().sin_cos();
    let points = [(-5.5, -2.5), (0., 3.), (5.5, -2.5)]
        .map(|(x, y)| (CENTER + cos * x + sin * y, CENTER - sin * x + cos * y));
    polyline(path, &points);
}

#[test]
fn turns_preserve_static_glyphs_and_share_intermediate_angles() {
    use IconKind::{ChevronDown, ChevronRight, ChevronTurn, ChevronUp};
    assert_eq!(IconKind::tree_chevron(0.), ChevronRight);
    assert_eq!(IconKind::tree_chevron(1.), ChevronDown);
    assert_eq!(IconKind::disclosure_chevron(0.), ChevronDown);
    assert_eq!(IconKind::disclosure_chevron(0.5), ChevronRight);
    assert_eq!(IconKind::disclosure_chevron(1.), ChevronUp);
    assert_eq!(IconKind::tree_chevron(0.5), ChevronTurn(45));
    assert_eq!(
        IconKind::tree_chevron(0.5),
        IconKind::disclosure_chevron(0.25)
    );
}
