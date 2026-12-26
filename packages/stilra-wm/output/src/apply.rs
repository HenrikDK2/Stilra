//! Applying configured output scales, positions and transforms to the output
//! list. The compositor root owns the data and lends it through
//! [`ScaleContext`]; follow-up work (repacking, damage, traces, protocol
//! events) stays with the caller, driven by the returned [`Applied`].

use crate::outputs::Output;
use crate::scale::Scale;
use stilra_scale::Transform;
use wm_core_api::layout::Rect;
use wm_settings::config::{NamedOutput, XwaylandScale};

/// Scale policy of the loaded config, owned by the compositor root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScalePolicy {
    /// X11 clients draw at output pixels (`output { xwayland-scale native }`).
    pub xnative: bool,
    /// Configured transforms apply; off on KMS, where the backend rotates.
    pub output_transforms: bool,
    /// Scale in 120ths configured for the primary output, if any.
    pub configured_scale: Option<u32>,
}

impl Default for ScalePolicy {
    fn default() -> Self {
        Self {
            xnative: true,
            output_transforms: true,
            configured_scale: None,
        }
    }
}

impl ScalePolicy {
    /// X root units use one scale across the packed canvas.
    pub fn xscale(&self, scale: Scale) -> Scale {
        if self.xnative { Scale::ONE } else { scale }
    }
}

/// Everything [`apply_scales`] reads or writes.
pub struct ScaleContext<'a> {
    pub policy: &'a mut ScalePolicy,
    /// Plugged outputs.
    pub outputs: &'a mut [Output],
    /// Outputs turned off or unplugged; they keep their settings for return.
    pub unplugged: &'a mut [Output],
}

/// The `output` sections of a config to apply.
pub struct ScaleRequest<'a> {
    /// `output { scale }` in 120ths; `None` keeps scale 1.
    pub scale_120: Option<u32>,
    pub named: &'a [NamedOutput],
    pub xwayland: XwaylandScale,
    /// Record each registered output's canvas before the change.
    pub record_previous: bool,
}

/// Result of [`apply_scales`].
#[derive(Debug, PartialEq, Eq)]
pub struct Applied {
    /// Any output or the X11 scale mode changed.
    pub changed: bool,
    /// `(id, canvas before, own settings changed)` per registered output,
    /// when requested.
    pub previous: Vec<(u32, Rect, bool)>,
}

/// Sets each output's scale (`output NAME { scale }`, else `output { scale }`,
/// else 1), logical position (`output NAME { position }`) and transform.
pub fn apply_scales(context: ScaleContext<'_>, request: &ScaleRequest<'_>) -> Applied {
    let ScaleContext {
        policy,
        outputs,
        unplugged,
    } = context;
    let native = request.xwayland == XwaylandScale::Native;
    let mut applied = Applied {
        changed: native != policy.xnative,
        previous: Vec::new(),
    };

    policy.xnative = native;

    for output in outputs.iter_mut().chain(unplugged.iter_mut()) {
        let settings = output.settings(request.named);
        let units = settings
            .as_ref()
            .and_then(|o| o.scale_120)
            .or(request.scale_120);
        let scale = units.map_or(Scale::ONE, Scale::from_120);
        let position = settings.as_ref().and_then(|o| o.position);

        let transform = if policy.output_transforms {
            settings.and_then(|o| o.transform).unwrap_or_default()
        } else {
            Transform::Normal
        };

        let output_changed = scale != output.scale
            || position != output.configured_position
            || transform != output.transform;
        applied.changed |= output_changed;

        if request.record_previous && output.global.is_some() {
            applied
                .previous
                .push((output.id, output.canvas, output_changed));
        }

        output.scale = scale;
        output.configured_position = position;
        output.set_transform(transform);
    }

    policy.configured_scale = outputs
        .get(crate::outputs::primary(outputs, request.named))
        .and_then(|output| output.settings(request.named))
        .and_then(|output| output.scale_120)
        .or(request.scale_120);

    applied
}

#[cfg(test)]
#[test]
fn configured_scale_comes_from_the_selected_primary() {
    let mut policy = ScalePolicy::default();
    let mut outputs = [Output::new(1, 1280, 720), Output::new(2, 1280, 720)];
    outputs[0].name = "eDP-1".into();
    outputs[1].name = "DP-1".into();
    let mut first = NamedOutput::new("eDP-1");
    first.scale_120 = Some(120);
    let mut second = NamedOutput::new("DP-1");
    second.scale_120 = Some(180);
    second.primary = true;

    apply_scales(
        ScaleContext {
            policy: &mut policy,
            outputs: &mut outputs,
            unplugged: &mut [],
        },
        &ScaleRequest {
            scale_120: None,
            named: &[first, second],
            xwayland: XwaylandScale::Native,
            record_previous: false,
        },
    );
    assert_eq!(policy.configured_scale, Some(180));
}
