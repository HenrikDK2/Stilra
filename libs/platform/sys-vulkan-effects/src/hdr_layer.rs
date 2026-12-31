use super::blur::Layer;
use super::layers::Kind;
use super::{Area, HdrSceneParams, Uploads};
use crate::prelude::*;
use std::io::Result;
use stilra_sys_vulkan_resources::hdr_params::validate_params;
/// `Uploads` methods of this module.
pub trait UploadsHdrLayer {
    /// Begins an offscreen 10-bpc Gamma 2.2 HDR backdrop layer covering output `area`.
    fn hdr_layer(&mut self, area: Area, params: HdrSceneParams) -> Result<Layer<'_>>;
}

impl UploadsHdrLayer for Uploads<'_> {
    #[inline]
    fn hdr_layer(&mut self, area: Area, params: HdrSceneParams) -> Result<Layer<'_>> {
        validate_params(params)?;
        self.begin_layer(area, Kind::HdrLayer, Some(params))
    }
}
