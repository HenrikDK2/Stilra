//! Read-only primary-plane rotation planning.

use super::Options;
use stilra_scale::Transform;
use stilra_sys_display::drm::Property;

pub(super) fn configured(options: &Options, name: &str) -> Transform {
    options
        .named
        .iter()
        .find(|output| output.name == name)
        .map_or(Transform::Normal, |output| output.transform)
}

pub(super) fn print(name: &str, transform: Transform, property: Option<&Property>) {
    if transform == Transform::Normal {
        return;
    }

    let planned = property.and_then(|property| {
        let native = transform.inverse() as u32;
        let rotation = ["rotate-0", "rotate-90", "rotate-180", "rotate-270"][native as usize & 3];
        let bit = |name| {
            let (index, _) = property.enums.iter().find(|(_, label)| label == name)?;
            1_u64.checked_shl(u32::try_from(*index).ok()?)
        };

        let rotation = bit(rotation)?;
        let reflection = if native >= 4 { bit("reflect-x")? } else { 0 };

        Some((property.id, rotation | reflection))
    });

    if let Some((id, value)) = planned {
        println!(
            "{name} transform={} plane rotation id={id} value={value}",
            transform.label()
        );
    } else {
        println!(
            "{name} transform={} composition rotation",
            transform.label()
        );
    }
}
