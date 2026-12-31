use super::{DirectPresent, PresentPath};

/// Client buffers shown without composition, and the planes that show them.
pub(crate) struct DirectScanout {
    pub(crate) presented: Option<DirectPresent>,
    /// How the backend would take a shm buffer this frame.
    pub(crate) shm_path: PresentPath,
    /// The backend presents CPU-readable dma-bufs without a copy: headless always, KMS
    /// while plane scanout runs (set each frame by the KMS draw).
    pub(crate) cpu_dmabuf: bool,
    pub(crate) allow_tearing: bool,
    pub(crate) async_flip: bool,
    pub(crate) path: Option<PresentPath>,
    pub(crate) planes: Option<Box<crate::render::planes::Planner>>,
    /// Device number of the KMS node the planes belong to, the SCANOUT tranche's target;
    /// `None` without one (the dma-buf main device then).
    pub(crate) device: Option<u64>,
    pub(crate) scanout: Option<Box<crate::backend::kms::scanout::Scanout>>,
    pub(crate) retirement: crate::backend::kms::scanout::Retirement,
}

impl Default for DirectScanout {
    fn default() -> Self {
        Self {
            presented: None,
            shm_path: PresentPath::Direct,
            cpu_dmabuf: false,
            allow_tearing: true,
            async_flip: false,
            path: None,
            planes: None,
            device: None,
            scanout: None,
            retirement: Default::default(),
        }
    }
}
