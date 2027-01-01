use crate::{retirement::Retirement, scanout::Scanout};
use wm_commit_model::direct::DirectPresent;
use wm_kms_scanout::planes::Planner;
use wm_trace_model::PresentPath;

/// Client buffers shown without composition, and the planes that show them.
pub struct DirectScanout {
    pub presented: Option<DirectPresent>,
    /// How the backend would take a shm buffer this frame.
    pub shm_path: PresentPath,
    /// The backend presents CPU-readable dma-bufs without a copy: headless always, KMS
    /// while plane scanout runs (set each frame by the KMS draw).
    pub cpu_dmabuf: bool,
    pub allow_tearing: bool,
    pub async_flip: bool,
    pub path: Option<PresentPath>,
    pub planes: Option<Box<Planner>>,
    /// Device number of the KMS node the planes belong to, the SCANOUT tranche's target;
    /// `None` without one (the dma-buf main device then).
    pub device: Option<u64>,
    pub scanout: Option<Box<Scanout>>,
    pub retirement: Retirement,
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
