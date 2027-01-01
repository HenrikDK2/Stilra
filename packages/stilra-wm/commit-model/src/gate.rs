//! Why a surface is not textured-only: bits of the `surface-lazy-gate` profile event.

pub const NO_GPU: u32 = 1 << 0;
pub const SIZE: u32 = 1 << 1;
pub const ALPHA: u32 = 1 << 2;
pub const BUFFER_TEN_BIT: u32 = 1 << 3;
pub const HIDDEN: u32 = 1 << 4;
pub const TEN_BIT: u32 = 1 << 5;
pub const PIXELS_LOST: u32 = 1 << 6;
pub const CAPTURED: u32 = 1 << 7;
pub const RESAMPLE: u32 = 1 << 8;
pub const SOLID: u32 = 1 << 9;
pub const COLOR: u32 = 1 << 10;
pub const HDR: u32 = 1 << 11;
pub const HELD: u32 = 1 << 12;
pub const DMABUF: u32 = 1 << 13;
// 1 << 14 was NATIVE_SCALED: native-scaled images now take commits (`RESAMPLE`).
// 1 << 15 was EFFECTS: the GPU blur samples the wallpaper texture, and the software
// renderer's backdrop readers have no `gpu`, so no gate applies to background layers.
pub const CAPTURE_BLOCKS: u32 = 1 << 17;
pub const TEXTURE: u32 = 1 << 18;
// 1 << 19 was DIFF: a surface whose row diff paid kept its pixels to diff against.
// Textured-only commits diff against a table of row hashes (`wm_buffer::shm::rows`).
pub const CORNERS: u32 = 1 << 20;
