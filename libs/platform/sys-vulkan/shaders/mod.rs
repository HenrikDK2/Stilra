//! Draw QUAD as a four-vertex triangle strip, first vertex zero, no vertex
//! buffers, positive-height destination viewport. Scissor clips without
//! changing UVs. Fragment shaders read a combined image sampler at set 0,
//! binding 0 (except FILL). Use non-sRGB image views for electrical RGB.
//! BLIT, FILL, ROUNDED and COLOR emit premultiplied RGBA: blend ONE,
//! ONE_MINUS_SRC_ALPHA. COLOR writes destination-linear light in cd/m² into
//! an RGBA16F target; ENCODE reads that target texel for texel and writes
//! rounded PQ codes into A2R10G10B10_UNORM_PACK32 (XR30).
//! SHADOW overwrites a BGRA8 surface texture with premultiplied SDR codes.
//! The unified 10-bpc Gamma 2.2 HDR scene shaders (`BLIT_HDR`, `ROUNDED_HDR`,
//! `COLOR_HDR`, `BLUR_HDR`, `FROSTED_HDR`) composite in `A2B10G10R10_UNORM_PACK32`,
//! `ENCODE_HDR`/`ICC_HDR` encode PQ scanout codes, and `HDR_TO_SDR` converts captures.

/// First word of every SPIR-V module (SPIR-V specification, section 2.3).
const SPIRV_MAGIC: u32 = 0x0723_0203;

/// Decode little-endian SPIR-V bytes into words at compile time. Fails the
/// build when the length is not a word multiple or the magic number is wrong.
const fn spirv_words<const WORDS: usize>(bytes: &[u8]) -> [u32; WORDS] {
    assert!(bytes.len() == 4 * WORDS);

    let mut words = [0; WORDS];
    let mut word = 0;

    while word < WORDS {
        let byte = 4 * word;
        words[word] = u32::from_le_bytes([
            bytes[byte],
            bytes[byte + 1],
            bytes[byte + 2],
            bytes[byte + 3],
        ]);
        word += 1;
    }

    assert!(words[0] == SPIRV_MAGIC);

    words
}

/// Embed a compiled shader as a `&[u32]` SPIR-V word slice.
///
/// `shader!(QUAD, "quad.vert.spv");` expands to:
///
/// ```ignore
/// pub static QUAD: &[u32] = {
///     const BYTES: &[u8] = include_bytes!("quad.vert.spv");
///     const WORDS: [u32; BYTES.len() / 4] = spirv_words(BYTES);
///     &WORDS
/// };
/// ```
macro_rules! shader {
    ($name:ident, $file:literal) => {
        pub static $name: &[u32] = {
            const BYTES: &[u8] = include_bytes!($file);
            const WORDS: [u32; BYTES.len() / 4] = spirv_words(BYTES);
            &WORDS
        };
    };
}

shader!(QUAD, "quad.vert.spv");
shader!(BLIT, "blit.frag.spv");
shader!(BOTTOM, "bottom.frag.spv");
shader!(SDR, "sdr.frag.spv");
shader!(FILL, "fill.frag.spv");
shader!(ROUNDED, "rounded.frag.spv");
shader!(BLUR, "blur.frag.spv");
shader!(FROSTED, "frosted.frag.spv");
shader!(COLOR, "color.frag.spv");
shader!(ENCODE, "encode.frag.spv");
shader!(COLOR_PQ, "color_pq.frag.spv");
shader!(ICC, "icc.frag.spv");
shader!(DISPLAY, "display.frag.spv");
shader!(SHADOW, "shadow.frag.spv");
shader!(BLIT_HDR, "blit_hdr.frag.spv");
shader!(ROUNDED_HDR, "rounded_hdr.frag.spv");
shader!(COLOR_HDR, "color_hdr.frag.spv");
shader!(ENCODE_HDR, "encode_hdr.frag.spv");
shader!(ICC_HDR, "icc_hdr.frag.spv");
shader!(HDR_TO_SDR, "hdr_to_sdr.frag.spv");
shader!(BLUR_HDR, "blur_hdr.frag.spv");
shader!(FROSTED_HDR, "frosted_hdr.frag.spv");

mod hdr_scene;
pub use hdr_scene::{
    BlitHdr, BlurHdr, EncodeHdr, FrostedHdr, HDR_COLOR_DITHER, HDR_FLAG_DITHER,
    HDR_FLAG_PASSTHROUGH, RoundedHdr,
};

/// Premultiplied source, opacity in [0, 1]. All pushes are fragment stage, offset zero.
#[repr(C)]
pub struct Blit {
    pub opacity: f32,
    pub signal_gain: f32,
    pub crop: [i32; 4],
    /// For edge padding, the placed image in attachment pixels. Zero for a regular draw.
    pub edge_image: [f32; 4],
}

/// Premultiplied RGBA in attachment space.
#[repr(C)]
pub struct Fill {
    pub rgba: [f32; 4],
}

/// Inset border, premultiplied RGBA. Size, corner radius and border width in pixels.
#[repr(C)]
pub struct Rounded {
    pub border: [f32; 4],
    pub size: [f32; 2],
    pub radius: f32,
    pub width: f32,
    pub opacity: f32,
}

/// Draw pass 3 (cell samples) or 4 (full 4×4 averages) when scale > 1, 0 (horizontal), 1
/// (vertical), then 2 (reconstruct).
/// Use floating-point intermediates and include the convolution halo plus the
/// next grid row/column for reconstruction, even beyond output edges. Only
/// the original scene clamps to output bounds. Output-aligned grid per effects/blur.rs:
/// double scale from 1 while 12*scale <= radius; sigma = sqrt(max(0,
/// (radius/(2*scale))^2 - (scale > 1 ? 0.25 : 0))); reach = ceil(3.5*sigma).
#[repr(C)]
pub struct Blur {
    /// Global coordinate of framebuffer texel (0,0), in grid cells for passes 0/1/3/4,
    /// output pixels for pass 2.
    pub dst_origin: [i32; 2],
    /// Global coordinate of source texel (0,0), in pixels for passes 3/4 (and pass
    /// 0 at scale 1), cells otherwise.
    pub src_origin: [i32; 2],
    /// Source texels in use from (0,0); reads clamp into them.
    pub src_size: [i32; 2],
    pub scale: i32,
    /// Weight of kernel tap 1 relative to tap 0: exp(-0.5 / sigma^2).
    pub ratio: f32,
    pub reach: i32,
    pub pass: i32,
    /// Frost strength in percent, applied by pass 2 per effects/frost.rs.
    pub frost: i32,
    /// Reciprocal of the summed kernel weights.
    pub norm: f32,
    /// Pass 4: position of the clamped source inside a larger texture.
    pub src_offset: [i32; 2],
}

/// `Color::src_tf` flag: the source is opaque, its alpha channel undefined.
pub const OPAQUE: u32 = 1 << 8;

/// `Color::src_tf` flag of SHADOW: write transparent black.
pub const SHADOW_CLEAR: u32 = 1 << 9;

/// Parameters from stilra-color Transform::new. Transfer codes: 0 sRGB, 1 PQ, 2 HLG,
/// 3 gamma 2.2, 4 linear; `src_tf` bit 8 (`OPAQUE`) treats source alpha as one,
/// bit 9 (`CLEAR`, SHADOW only) writes transparent black.
/// Curves contain reference white and peak (nits), HLG system gamma and beta.
/// Input is full-range premultiplied electrical RGB; output premultiplied light
/// (COLOR) or premultiplied eight-bit codes of an SDR destination (SHADOW).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Color {
    /// Source-to-destination primaries matrix including vividness. The fourth lanes
    /// hold target width, height and x for stepped sampling (y in dst.w).
    /// DISPLAY instead reads veil alpha and mode from the first two.
    pub rows: [[f32; 4]; 3],
    pub src: [f32; 4],
    pub dst: [f32; 4],
    /// Y row of source and destination RGB-to-XYZ matrices.
    pub src_y: [f32; 3],
    pub src_tf: u32,
    pub dst_y: [f32; 3],
    pub dst_tf: u32,
    /// BT.2390 black, span, maximum and lift in PQ space. Zero span disables tone mapping.
    pub tone: [f32; 4],
}

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<Blit>() == 40 && offset_of!(Blit, edge_image) == 24);
    assert!(size_of::<Fill>() == 16);
    assert!(size_of::<Rounded>() == 36 && offset_of!(Rounded, opacity) == 32);
    assert!(size_of::<Blur>() == 56 && offset_of!(Blur, src_offset) == 48);
    assert!(offset_of!(Blur, norm) == 44);
    assert!(size_of::<Color>() == 128 && offset_of!(Color, tone) == 112);
};
