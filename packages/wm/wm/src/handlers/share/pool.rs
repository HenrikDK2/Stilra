//! `wm_share_pool_v1`: slot ring allocation and arming.

use super::{
    protocol::{
        wm_share_pool_v1::{self as pool, CaptureError, WmSharePoolV1},
        wm_share_session_v1::{self as session, WmShareSessionV1},
        wm_share_v1::Memory,
    },
    session::{PoolData, XRGB8888, fail_pending},
};

use std::os::fd::AsFd;

use super::super::*;
use crate::{
    capture::{
        CaptureEvent,
        ring::{ArmError, Ring, SLOT_RANGE},
    },
    trace::Event,
};

use wayland_server::backend::ClientId;

/// `buffer_pool` arguments.
pub(super) struct PoolRequest {
    pub(super) serial: u32,
    pub(super) slots: u32,
    pub(super) fourcc: u32,
    /// `modifiers` holds LINEAR.
    pub(super) linear: bool,
    pub(super) memory: u32,
    pub(super) max: (u32, u32),
}

impl State {
    pub(super) fn buffer_pool(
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

        let valid = SLOT_RANGE.contains(&request.slots)
            && (1..=stream.max.0 as u32).contains(&width)
            && (1..=stream.max.1 as u32).contains(&height)
            && request.fourcc == XRGB8888
            && memory_offered;

        if !valid {
            object.post_error(session::Error::BadPool, "pool outside the constraints");
            return;
        }

        let with_dmabuf = request.memory & dmabuf != 0;

        let Ok(mut ring) = Ring::allocate(request.slots, width as i32, height as i32, with_dmabuf)
        else {
            pool.alloc_failed();
            return;
        };

        // The previous pool turns inert; its pending captures fail.
        fail_pending(stream);

        for (index, slot) in ring.slots.iter().enumerate() {
            pool.slot_memfd(
                index as u32,
                slot.file.as_fd(),
                0,
                ring.stride as u32,
                ring.size as u32,
            );

            // One plane: the dma-buf wraps the same pages as the memfd.
            if let Some(dmabuf) = &slot.dmabuf {
                pool.slot_dmabuf(index as u32, 0, dmabuf.as_fd(), 0, ring.stride as u32);
            }
        }

        pool.done(XRGB8888, 0, 0, width, height);
        ring.damage_all();
        stream.ring = Some(ring);
        stream.renegotiated = false;
        stream.pool = Some(pool);

        if stream.traced() {
            self.trace.push(Event::Capture(CaptureEvent::Format {
                id,
                kind: if with_dmabuf {
                    crate::capture::Kind::Dmabuf
                } else {
                    crate::capture::Kind::Shm
                },
                fourcc: crate::capture::XRGB8888,
                width: width as i32,
                height: height as i32,
            }));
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

        // Pending captures of a destroyed pool are dropped without events.
        if stream.pool.as_ref() == Some(object) {
            stream.pool = None;
            stream.ring = None;
        }
    }
}
