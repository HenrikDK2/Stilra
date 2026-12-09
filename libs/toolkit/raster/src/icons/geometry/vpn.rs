use super::{
    IconKind::{self, *},
    polyline,
};

use crate::Path;

/// The shape carries the state: a bare shield when off, a faint check while connecting and
/// a full check when connected.
pub(super) fn build(kind: IconKind, outline: &mut Path, dim: &mut Path) {
    polyline(outline, &[(12., 3.), (19., 5.8), (19., 11.2)]);
    outline.quad_to(19., 17.5, 12., 21.);
    outline.quad_to(5., 17.5, 5., 11.2);
    outline.line_to(5., 5.8);
    outline.close();

    let check = match kind {
        Vpn => outline,
        VpnConnecting => dim,
        _ => return,
    };

    polyline(check, &[(9., 11.8), (11.2, 14.), (15.2, 10.)]);
}
