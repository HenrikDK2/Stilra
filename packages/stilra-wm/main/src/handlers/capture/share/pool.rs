//! `wm_share_pool_v1`: slot ring allocation and arming.

use super::protocol::wm_share_pool_v1::CaptureError;
use super::protocol::wm_share_pool_v1::WmSharePoolV1;
use super::protocol::wm_share_pool_v1::{self as pool};
use super::protocol::wm_share_session_v1::WmShareSessionV1;
use super::protocol::wm_share_session_v1::{self as session};
use super::protocol::wm_share_v1::Memory;
use super::session::PoolData;

use crate::capture::hdr_stream::XR30;
use crate::capture::jobs::Owner;
use crate::capture::ring::ArmError;
use crate::capture::ring::Ring;
use crate::capture::ring::SLOT_RANGE;
use crate::capture::stream::XRGB8888;
use crate::handlers::*;

use wayland_server::backend::ClientId;

/// `buffer_pool` arguments.
pub(crate) struct PoolRequest {
    pub(super) serial: u32,
    pub(super) slots: u32,
    pub(super) fourcc: u32,
    /// `modifiers` holds LINEAR.
    pub(super) linear: bool,
    pub(super) memory: u32,
    pub(super) max: (u32, u32),
}

pub(crate) trait SharePools {
    fn buffer_pool(
        &mut self,
        object: &WmShareSessionV1,
        id: u32,
        pool: WmSharePoolV1,
        request: &PoolRequest,
    );
}

impl SharePools for State {
    fn buffer_pool(
        &mut self,
        object: &WmShareSessionV1,
        id: u32,
        pool: WmSharePoolV1,
        request: &PoolRequest,
    ) {
        let Some(stream) = self.capture.stream_mut(id) else {
            pool.alloc_failed();
            return;
        };

        if request.serial == 0 || request.serial > stream.serial {
            object.post_error(session::Error::EarlyPool, "serial never sent");
            return;
        }

        if request.serial < stream.serial {
            pool.alloc_failed();
            return;
        }

        let (width, height) = request.max;
        let memfd = Memory::Memfd as u32;
        let dmabuf = Memory::Dmabuf as u32;

        // Memfd always; dma-bufs only for share-dmabuf apps that accept LINEAR.
        let memory_offered = request.memory == memfd
            || (request.memory == memfd | dmabuf && stream.dmabuf && request.linear);

        let format_offered = request.fourcc == XRGB8888
            || (request.fourcc == XR30 && stream.pq_offered && request.memory == memfd);

        let valid = SLOT_RANGE.contains(&request.slots)
            && (1..=stream.max.0 as u32).contains(&width)
            && (1..=stream.max.1 as u32).contains(&height)
            && format_offered
            && memory_offered;

        if !valid {
            object.post_error(session::Error::BadPool, "pool outside the constraints");
            return;
        }

        let with_dmabuf = request.memory & dmabuf != 0;
        let slots = request.slots;
        let fourcc = request.fourcc;
        let owner = Owner::Pool(id, pool.id().protocol_id());

        // udmabuf pins every page at creation (about 2 ms per 8 MB slot): the
        // worker allocates, `pool_allocated` announces the slots.
        let allocate =
            move || Ring::allocate(slots, width as i32, height as i32, with_dmabuf, fourcc);

        // A pool requested before the previous one finished allocating replaces it.
        if let Some(superseded) = stream.allocating.replace(pool.clone()) {
            superseded.alloc_failed();
        }

        if self
            .capture
            .jobs
            .allocate(&self.sync.poll, owner, allocate)
            .is_err()
        {
            pool.alloc_failed();

            if let Some(stream) = self.capture.stream_mut(id) {
                stream.allocating = None;
            }
        }
    }
}

impl Dispatch<WmSharePoolV1, PoolData> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &WmSharePoolV1,
        request: pool::Request,
        data: &PoolData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let pool::Request::Capture { slot } = request else {
            return;
        };

        let ring = state
            .capture
            .stream_mut(data.0)
            .filter(|stream| stream.pool.as_ref() == Some(object))
            .and_then(|stream| stream.ring.as_mut());

        let Some(ring) = ring else {
            object.capture_failed(slot, CaptureError::Stale);
            return;
        };

        match ring.arm(slot) {
            Ok(()) => {}
            Err(ArmError::BadSlot) => object.post_error(pool::Error::BadSlot, "slot out of range"),
            Err(ArmError::AlreadyArmed) => {
                object.post_error(pool::Error::AlreadyArmed, "slot already armed")
            }
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, object: &WmSharePoolV1, data: &PoolData) {
        let Some(stream) = state.capture.stream_mut(data.0) else {
            return;
        };

        // A pool destroyed while allocating never announces its slots.
        if stream.allocating.as_ref() == Some(object) {
            stream.allocating = None;
        }

        // Pending captures of a destroyed pool are dropped without events.
        if stream.pool.as_ref() != Some(object) {
            return;
        }

        stream.pool = None;
        let ring = stream.ring.take();
        state.capture.jobs.release(&state.sync.poll, ring);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
