//! Restoring a texture-only surface from its last shm attachment.
//!
//! A client may destroy its wl_buffer as soon as we send release. For commits
//! with a complete row hash table we can still check a snapshot of the backing
//! against the committed image. Keep that buffer's server data (including its
//! pool budget charge), never a DirectPresent lease that would delay release.
//! Other commits can only use a still-live wl_buffer as before.

use super::{PixelStorage, Rect, State, Surface, shm_copy::diff};
use crate::handlers::Buffer;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::{Resource, Weak};

/// Pools at or above this size are never pinned strongly across buffer destruction.
const LARGE_POOL_BYTES: usize = 1024 * 1024;

pub(super) enum Source {
    Live(Weak<WlBuffer>),
    Hashed(WlBuffer),
}

impl Surface {
    pub(super) fn note_shm_source(&mut self, buffer: &WlBuffer) {
        let large_pool = buffer
            .data::<Buffer>()
            .is_some_and(|shm| shm.map.len() >= LARGE_POOL_BYTES);
        self.shm_source = Some(
            if self.lazy && self.rows.complete() && buffer.is_alive() && !large_pool {
                Source::Hashed(buffer.clone())
            } else {
                Source::Live(buffer.downgrade())
            },
        );
    }

    /// Once the hashes are gone we cannot verify a destroyed buffer.
    pub(super) fn release_hashed_source(&mut self) {
        if let Some(Source::Hashed(buffer)) = &self.shm_source {
            self.shm_source = Some(Source::Live(buffer.downgrade()));
        }
    }
}

impl State {
    /// Publish only a complete image. A truncated or reused pool leaves the
    /// surface to the repaint request.
    pub(super) fn reimport_lost_pixels(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let (resource, verify) = match &surface.shm_source {
            Some(Source::Live(weak)) => (weak.upgrade().ok(), false),
            Some(Source::Hashed(buffer)) => (Some(buffer.clone()), true),
            None => return false,
        };
        let Some(buffer) = resource.as_ref().and_then(Resource::data::<Buffer>) else {
            return false;
        };

        let limit = self.import_limit(index);
        if buffer.w > limit.0
            || buffer.h > limit.1
            || buffer.alpha != surface.alpha
            || buffer.ten_bit
            || surface.ten_bit
            || surface.hdr.is_some()
            || surface.held.is_some()
        {
            return false;
        }

        let stride = buffer.w as usize * 4;
        let rows = buffer.h as usize;
        let Ok(map) = buffer.read_mapping() else {
            return false;
        };
        let mut pixels = PixelStorage::new(stride * rows);
        if !map.copy_rows(
            buffer.offset,
            buffer.stride,
            &mut pixels,
            stride,
            stride,
            rows,
        ) || (verify && !matches_commit(&pixels, stride, surface.rows.hashes()))
        {
            return false;
        }

        let surface = &mut self.surfaces[index];
        surface.scaling.other = None;
        surface.scaling.gpu_pixels = None;
        surface.pixels = pixels;
        surface.solid_rows.clear();
        surface.set_shm_image(Rect::new(0, 0, buffer.w, buffer.h), buffer);
        surface.pixels_lost = false;
        self.show_buffer_image(index);

        if let Some(rect) = self.surfaces[index].rect {
            self.dirty.add(rect);
        }

        true
    }
}

/// Check the private copy, so a client cannot change it between check and use.
fn matches_commit(pixels: &[u8], stride: usize, expected: &[u64]) -> bool {
    let mut hashes = Vec::with_capacity(expected.len());
    if stilra_sys_pixels::row_hash::append(pixels, stride, stride, &mut hashes) {
        hashes == expected
    } else {
        pixels
            .chunks_exact(stride)
            .map(diff::hash)
            .eq(expected.iter().copied())
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::{os::unix::fs::FileExt, sync::Arc};

    #[stilra_unit::test]
    fn destroyed_buffer_must_still_match_every_committed_row() {
        for changed in [false, true] {
            let (mut display, mut state, _client) = crate::backend::kms::cursor_state();
            let handle = display.handle();
            let surface = &mut state.surfaces[1];
            let client = surface.obj.client().unwrap();
            let buffer = Buffer::test_shm(&client, 32, 3);
            let file = buffer.file.clone();
            let mapping = Arc::downgrade(&buffer.map);
            let image = [0x67; 32 * 4 * 3];
            file.write_all_at(&image, 0).unwrap();
            let bounds = Rect::new(0, 0, buffer.w, buffer.h);
            surface.set_shm_image(bounds, &buffer);
            surface.lazy = true;
            surface.rows.seed(
                diff::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0)
                    .unwrap()
                    .hashes,
            );
            let resource = client
                .create_resource::<WlBuffer, _, State>(&handle, 1, buffer)
                .unwrap();
            surface.note_shm_source(&resource);
            handle
                .backend_handle()
                .destroy_object::<State>(&resource.id())
                .unwrap();
            drop(resource);
            // Drain the pending destructor even though this client has no requests ready.
            if let Err(error) = display
                .backend()
                .dispatch_single_client(&mut state, client.id())
            {
                assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
            }

            assert!(mapping.upgrade().is_some());
            if changed {
                // A client repurposed the final pixel of its released pool.
                file.write_all_at(&[0x99], image.len() as u64 - 1).unwrap();
            }

            state.forget_lazy_pixels();
            let surface = &state.surfaces[1];
            assert_eq!(surface.pixels_lost, changed);
            if changed {
                assert!(surface.pixels.iter().all(|&pixel| pixel == 0));
            } else {
                assert_eq!(&*surface.pixels, &image);
            }
            assert!(
                mapping.upgrade().is_none(),
                "recovery left the pool charged"
            );
        }
    }

    #[stilra_unit::test]
    fn detach_releases_recovery_source_and_partial_hashes_never_hold_it() {
        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        let client = surface.obj.client().unwrap();
        let resource = client
            .create_resource::<WlBuffer, _, State>(
                &display.handle(),
                1,
                Buffer::test_shm(&client, 2, 1),
            )
            .unwrap();
        surface.lazy = true;
        surface.rows.seed(vec![diff::UNKNOWN]);
        surface.note_shm_source(&resource);
        assert!(matches!(surface.shm_source, Some(Source::Live(_))));

        surface.rows.seed(vec![diff::hash(&[0; 8])]);
        surface.note_shm_source(&resource);
        assert!(matches!(surface.shm_source, Some(Source::Hashed(_))));
        surface.pending = crate::handlers::staged::Update::Clear;
        state.leave_lazy_for_other_buffer(1, false);
        assert!(state.surfaces[1].shm_source.is_none());
    }

    #[stilra_unit::test]
    fn large_pool_destroyed_buffer_is_not_pinned() {
        let (mut display, mut state, _client) = crate::backend::kms::cursor_state();
        let handle = display.handle();
        let surface = &mut state.surfaces[1];
        let client = surface.obj.client().unwrap();
        // 512 * 512 * 4 = 1 MiB == LARGE_POOL_BYTES.
        let buffer = Buffer::test_shm(&client, 512, 512);
        let mapping = Arc::downgrade(&buffer.map);
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);
        surface.set_shm_image(bounds, &buffer);
        surface.lazy = true;
        surface.rows.seed(vec![1; 512]);
        let resource = client
            .create_resource::<WlBuffer, _, State>(&handle, 1, buffer)
            .unwrap();
        surface.note_shm_source(&resource);
        assert!(matches!(surface.shm_source, Some(Source::Live(_))));

        handle
            .backend_handle()
            .destroy_object::<State>(&resource.id())
            .unwrap();
        drop(resource);
        if let Err(error) = display
            .backend()
            .dispatch_single_client(&mut state, client.id())
        {
            assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        }

        assert!(
            mapping.upgrade().is_none(),
            "large destroyed SHM pool must not remain strongly pinned"
        );
    }

    #[stilra_unit::test]
    fn unmapped_large_lazy_pool_is_not_pinned_as_hashed_source() {
        let (mut display, mut state, _client) = crate::backend::kms::cursor_state();
        let handle = display.handle();
        let surface = &mut state.surfaces[1];
        let client = surface.obj.client().unwrap();
        // 512 * 512 * 4 = 1 MiB == LARGE_POOL_BYTES, backed by an unmapped Mapping::lazy.
        let mut buffer = Buffer::test_shm(&client, 512, 512);
        let size = 512 * 512 * 4;
        buffer.map =
            Arc::new(stilra_sys::memory::Mapping::lazy(buffer.file.clone(), size).unwrap());
        assert!(!buffer.map.is_mapped());
        assert_eq!(buffer.map.mapped_bytes(), 0);
        assert_eq!(buffer.map.len(), LARGE_POOL_BYTES);

        let mapping = Arc::downgrade(&buffer.map);
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);
        surface.set_shm_image(bounds, &buffer);
        surface.lazy = true;
        surface.rows.seed(vec![1; 512]);
        let resource = client
            .create_resource::<WlBuffer, _, State>(&handle, 1, buffer)
            .unwrap();
        surface.note_shm_source(&resource);
        assert!(
            matches!(surface.shm_source, Some(Source::Live(_))),
            "unmapped large lazy pool must not be pinned as Source::Hashed"
        );

        handle
            .backend_handle()
            .destroy_object::<State>(&resource.id())
            .unwrap();
        drop(resource);
        if let Err(error) = display
            .backend()
            .dispatch_single_client(&mut state, client.id())
        {
            assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        }

        assert!(
            mapping.upgrade().is_none(),
            "destroyed unmapped large lazy pool must not remain strongly pinned"
        );
    }
}
