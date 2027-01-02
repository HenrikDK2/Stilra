//! Surfaces that each hold many buffers, for benchmarking `State::finish_dma_release`.
use crate::testing::scene::Scene;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm::internals::commit::dmabuf::queue_held;
use wm::internals::commit::dmabuf::release::DmabufReleaseStateOps as _;

/// `surfaces` surfaces with `held` queued commits each; every pass retires the first buffer
/// of each surface, which stays held, so the pass pays the full holds scan and releases nothing.
pub struct ReleaseLoad {
    scene: Scene,
    retired: Vec<WlBuffer>,
}

impl ReleaseLoad {
    pub fn new(surfaces: usize, held: usize) -> Self {
        let mut scene = Scene::new(1);
        let mut retired = Vec::new();

        for index in 0..surfaces {
            let surface = scene.surface(0, index as u32 + 2);

            for buffer in 0..held {
                let resource = scene.test_buffer(0);
                queue_held(&mut scene.state.surfaces[surface], &resource);

                if buffer == 0 {
                    retired.push(resource);
                }
            }
        }

        Self { scene, retired }
    }

    /// One frame's release pass.
    pub fn pass(&mut self) {
        for buffer in &self.retired {
            self.scene.state.sync.release.retire(Some(buffer.clone()));
        }

        self.scene.state.sync.release.submit();
        self.scene.state.finish_dma_release();
    }
}
