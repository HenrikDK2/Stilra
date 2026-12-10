//! Transform parameters for GPU shaders that reproduce `Transform::pixel` in floats.
use crate::curve::Curve;
use crate::{Transfer, Transform};

/// Flat parameters of one transform, in the push-constant layout of the Vulkan
/// COLOR shader (`stilra_sys_vulkan::shaders::Color`).
///
/// # Example
///
/// ```text
/// use stilra_color::{ColorDescription, Options, Primaries, Transfer, Transform};
///
/// let output = ColorDescription {
///     primaries: Primaries::Bt2020,
///     transfer: Transfer::Pq,
///     ..ColorDescription::default()
/// };
/// let params = Transform::new(&ColorDescription::default(), &output, Options::default()).shader();
///
/// assert_eq!(params.dst_tf, 1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaderTransform {
    /// Linear source RGB to linear destination RGB; the fourth lane is zero.
    pub rows: [[f32; 4]; 3],
    /// Source reference white and peak in cd/m², HLG system gamma and black lift.
    pub src: [f32; 4],
    /// Destination reference white and peak in cd/m², HLG system gamma and black lift.
    pub dst: [f32; 4],
    /// Relative luminance weights of the source primaries.
    pub src_y: [f32; 3],
    /// Source transfer code: 0 sRGB, 1 PQ, 2 HLG, 3 gamma 2.2, 4 linear.
    pub src_tf: u32,
    /// Relative luminance weights of the destination primaries.
    pub dst_y: [f32; 3],
    /// Destination transfer code, as `src_tf`.
    pub dst_tf: u32,
    /// BT.2390 roll-off: source black and span in PQ signal, destination maximum
    /// and black lift normalized to that span. Zero span disables tone mapping.
    pub tone: [f32; 4],
}

impl Transform {
    /// Parameters for a shader evaluating this transform per pixel.
    pub fn shader(&self) -> ShaderTransform {
        let rows = self.matrix.map(|[red, green, blue]| [red, green, blue, 0.]);
        let tone = self.tone.as_ref().map_or([0.; 4], |tone| tone.params());

        ShaderTransform {
            rows,
            src: curve_params(&self.src),
            dst: curve_params(&self.dst),
            src_y: self.src.luminance_weights,
            src_tf: transfer_code(self.src.kind),
            dst_y: self.dst.luminance_weights,
            dst_tf: transfer_code(self.dst.kind),
            tone,
        }
    }
}

fn curve_params(curve: &Curve) -> [f32; 4] {
    [curve.white, curve.peak, curve.gamma, curve.beta]
}

fn transfer_code(transfer: Transfer) -> u32 {
    match transfer {
        Transfer::Srgb => 0,
        Transfer::Pq => 1,
        Transfer::Hlg => 2,
        Transfer::Gamma22 => 3,
        Transfer::Linear => 4,
    }
}
