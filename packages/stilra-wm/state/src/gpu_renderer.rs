//! The root's renderer: the Vulkan renderer and what painting keeps between frames.

use wm_gpu_model::{
    banner::Texture as BannerTexture, blur::BlurCaches, dmabuf::Imports, holds::Holds,
    luts::Textures as ColorTextures, native::NativeImages, overview::Overview as GpuOverview,
    propagation::Propagation, retention::Retention, sprite::Sprite,
};

/// The root's renderer: the Vulkan renderer proper (`wm_gpu::Renderer`) and
/// what painting `State`'s scene keeps between frames.
pub struct GpuRenderer {
    /// Boxed: the renderer moves in and out of `State` several times a frame.
    pub core: Box<wm_gpu::Renderer<stilra_sys_vulkan_canvas::Canvas>>,
    pub propagation: Propagation,
    pub retention: Retention,
    pub caches: BlurCaches,
    pub overview: GpuOverview,
    pub imports: Imports,
    /// Client buffers held for a GPU copy, and their imports.
    pub shm_holds: Holds,
    pub native: NativeImages,
    pub cursor: Sprite,
    pub banner: BannerTexture,
    pub color: ColorTextures,
    /// Whether the last frame on the active view used the unified 10-bpc HDR scene.
    pub hdr_scene: bool,
}

impl GpuRenderer {
    pub fn new(core: wm_gpu::Renderer<stilra_sys_vulkan_canvas::Canvas>) -> Self {
        Self {
            core: Box::new(core),
            propagation: Propagation::default(),
            retention: Retention::default(),
            caches: BlurCaches::default(),
            overview: GpuOverview::default(),
            imports: Imports::default(),
            shm_holds: Holds::default(),
            native: NativeImages::default(),
            cursor: Sprite::default(),
            banner: BannerTexture::default(),
            color: ColorTextures::default(),
            hdr_scene: false,
        }
    }
}
