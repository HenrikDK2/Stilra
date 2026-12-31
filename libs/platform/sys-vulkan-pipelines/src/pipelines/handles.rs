//! Read access to the handles `QuadPipelines` owns, and the one unsafe way to swap a pipeline.
use super::*;

impl QuadPipelines {
    #[inline]
    pub fn device(&self) -> &Rc<Device> {
        &self.device
    }

    #[inline]
    pub fn functions(&self) -> &GraphicsFns {
        &self.functions
    }

    /// The table every draw of these pipelines records through.
    ///
    /// # Safety
    ///
    /// Each replaced entry must behave as the Vulkan command it stands for.
    #[inline]
    pub unsafe fn functions_mut(&mut self) -> &mut GraphicsFns {
        &mut self.functions
    }

    /// Whether `sim_counters` hooks and accounting are active.
    #[inline]
    pub fn instrumented(&self) -> bool {
        self.instrumented
    }

    /// Render pass and pipelines of the HDR output stage.
    #[inline]
    pub fn hdr(&self) -> &HdrPipelines {
        &self.hdr
    }

    #[inline]
    pub fn hdr_scene(&self) -> &HdrScenePipelines {
        &self.hdr_scene
    }

    /// The `pass` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn pass(&self) -> Handle {
        self.pass
    }

    /// The `set_layout` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn set_layout(&self) -> Handle {
        self.set_layout
    }

    /// The `sampler` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn sampler(&self) -> Handle {
        self.sampler
    }

    /// The `linear_sampler` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn linear_sampler(&self) -> Handle {
        self.linear_sampler
    }

    /// The `layout` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn layout(&self) -> Handle {
        self.layout
    }

    /// The `simple_blit` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn simple_blit(&self) -> Handle {
        self.simple_blit
    }

    /// The `layer_pass` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn layer_pass(&self) -> Handle {
        self.layer_pass
    }

    /// The `float_pass` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn float_pass(&self) -> Handle {
        self.float_pass
    }

    /// The `float_blur` handle. Owned by `self`: do not destroy it.
    #[inline]
    pub fn float_blur(&self) -> Handle {
        self.float_blur
    }

    /// Puts `pipeline` in slot `index` and returns the one it held, which the caller now owns.
    ///
    /// # Safety
    ///
    /// `pipeline` must be a live pipeline of this device and layout that nothing else destroys.
    pub unsafe fn replace_pipeline(&mut self, index: usize, pipeline: Handle) -> Handle {
        std::mem::replace(&mut self.pipelines[index], pipeline)
    }

    /// The `pipelines` handles. Owned by `self`: do not destroy them.
    #[inline]
    pub fn pipelines(&self) -> &[Handle; 4] {
        &self.pipelines
    }

    /// The `opaque` handles. Owned by `self`: do not destroy them.
    #[inline]
    pub fn opaque(&self) -> &[Handle; OPAQUE_PIPELINES] {
        &self.opaque
    }
}
