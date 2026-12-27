//! Push-constant layouts and flag bits for the unified 10-bpc Gamma 2.2 HDR
//! compositing shaders (`BLIT_HDR`, `ROUNDED_HDR`, `COLOR_HDR`, `ENCODE_HDR`,
//! `ICC_HDR`, `HDR_TO_SDR`, `BLUR_HDR`, `FROSTED_HDR`).

/// Flag bit 0 of `BlitHdr`, `RoundedHdr`, `EncodeHdr`, `BlurHdr`, `FrostedHdr`:
/// enable 10-bit blue-noise dithering (inverse-paired `1 - threshold` in `ENCODE_HDR`/`ICC_HDR`).
pub const HDR_FLAG_DITHER: u32 = 1 << 0;

/// Flag bit 1 of `BlitHdr`: source texels are already in Gamma 2.2 `H` (e.g. `Kind::HdrLayer`),
/// so skip the SDR-to-HDR matrix transform.
pub const HDR_FLAG_PASSTHROUGH: u32 = 1 << 1;

/// Flag bit 10 of `Color::src_tf` for `COLOR_HDR`: apply 10-bit blue-noise dither on opaque writes.
pub const HDR_COLOR_DITHER: u32 = 1 << 10;

/// Push constants of `BLIT_HDR` (92 bytes).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct BlitHdr {
    /// `M_sdr_to_dst * (W_out / peak_comp)` in `.xyz`; optional `dst_y` weights in `.w`.
    pub sdr_to_hdr: [[f32; 4]; 3],
    pub opacity: f32,
    pub signal_gain: f32,
    pub crop: [i32; 4],
    pub edge_image: [f32; 4],
    pub flags: u32,
}

/// Push constants of `ROUNDED_HDR` (108 bytes). Border is premultiplied in Gamma 2.2 `H`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RoundedHdr {
    pub sdr_to_hdr: [[f32; 4]; 3],
    pub border: [f32; 4],
    pub size: [f32; 2],
    pub radius: f32,
    pub width: f32,
    pub opacity: f32,
    pub signal_gain: f32,
    pub crop: [i32; 4],
    pub flags: u32,
}

/// Push constants of `ENCODE_HDR` and `ICC_HDR` (8 bytes).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct EncodeHdr {
    /// Compositing peak in cd/m² (`1.0` in the Gamma 2.2 `H` framebuffer).
    pub peak_comp: f32,
    /// Bit 0 (`HDR_FLAG_DITHER`): apply inverse-paired blue-noise dither (`1 - threshold`).
    pub flags: u32,
}

/// Push constants of `BLUR_HDR` (40 bytes).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct BlurHdr {
    pub dst_origin: [i32; 2],
    pub src_origin: [i32; 2],
    pub src_size: [i32; 2],
    pub scale: i32,
    pub frost: i32,
    /// `(W_out / peak_comp)^(1/2.2)` so frost tint stays at SDR luminance rather than `peak_comp`.
    pub sdr_white_g22: f32,
    pub flags: u32,
}

/// Push constants of `FROSTED_HDR` (88 bytes).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct FrostedHdr {
    pub sdr_to_hdr: [[f32; 4]; 3],
    pub dst_origin: [i32; 2],
    pub src_origin: [i32; 2],
    pub src_size: [i32; 2],
    pub scale: i32,
    pub opacity: f32,
    pub client_opacity: f32,
    pub flags: u32,
}

/// Maximum push-constant payload guaranteed by Vulkan 1.0.
const MAX_PUSH_BYTES: usize = 128;

const _: () = {
    use std::mem::{align_of, offset_of, size_of};

    assert!(size_of::<BlitHdr>() == 92 && size_of::<BlitHdr>() <= MAX_PUSH_BYTES);
    assert!(align_of::<BlitHdr>() == 4);
    assert!(offset_of!(BlitHdr, opacity) == 48);
    assert!(offset_of!(BlitHdr, signal_gain) == 52);
    assert!(offset_of!(BlitHdr, crop) == 56);
    assert!(offset_of!(BlitHdr, edge_image) == 72);
    assert!(offset_of!(BlitHdr, flags) == 88);

    assert!(size_of::<RoundedHdr>() == 108 && size_of::<RoundedHdr>() <= MAX_PUSH_BYTES);
    assert!(align_of::<RoundedHdr>() == 4);
    assert!(offset_of!(RoundedHdr, border) == 48);
    assert!(offset_of!(RoundedHdr, size) == 64);
    assert!(offset_of!(RoundedHdr, radius) == 72);
    assert!(offset_of!(RoundedHdr, width) == 76);
    assert!(offset_of!(RoundedHdr, opacity) == 80);
    assert!(offset_of!(RoundedHdr, signal_gain) == 84);
    assert!(offset_of!(RoundedHdr, crop) == 88);
    assert!(offset_of!(RoundedHdr, flags) == 104);

    assert!(size_of::<EncodeHdr>() == 8 && size_of::<EncodeHdr>() <= 32);
    assert!(align_of::<EncodeHdr>() == 4);
    assert!(offset_of!(EncodeHdr, flags) == 4);

    assert!(size_of::<BlurHdr>() == 40 && size_of::<BlurHdr>() <= MAX_PUSH_BYTES);
    assert!(align_of::<BlurHdr>() == 4);
    assert!(offset_of!(BlurHdr, src_origin) == 8);
    assert!(offset_of!(BlurHdr, src_size) == 16);
    assert!(offset_of!(BlurHdr, scale) == 24);
    assert!(offset_of!(BlurHdr, frost) == 28);
    assert!(offset_of!(BlurHdr, sdr_white_g22) == 32);
    assert!(offset_of!(BlurHdr, flags) == 36);

    assert!(size_of::<FrostedHdr>() == 88 && size_of::<FrostedHdr>() <= MAX_PUSH_BYTES);
    assert!(align_of::<FrostedHdr>() == 4);
    assert!(offset_of!(FrostedHdr, dst_origin) == 48);
    assert!(offset_of!(FrostedHdr, src_origin) == 56);
    assert!(offset_of!(FrostedHdr, src_size) == 64);
    assert!(offset_of!(FrostedHdr, scale) == 72);
    assert!(offset_of!(FrostedHdr, opacity) == 76);
    assert!(offset_of!(FrostedHdr, client_opacity) == 80);
    assert!(offset_of!(FrostedHdr, flags) == 84);
};

#[cfg(test)]
mod tests;
