//! The software cursor on KMS outputs without a cursor plane: the XR30 blends are in
//! `wm_core::sprite`, the check of what lies under the sprite is here.

pub(crate) use wm_core::sprite::{blend_xr30_row, expand_xr30};

pub(crate) use wm_render::sprite::sdr_under;
