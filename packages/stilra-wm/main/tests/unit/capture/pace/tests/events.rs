//! Client observations: readiness events and the pixels read after each event.

use std::{collections::BTreeMap, fs::File, os::unix::fs::FileExt};
use stilra_share_protocol::client::{wm_share_pool_v1 as pool, wm_share_session_v1 as session};
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_registry};

pub(super) const SIDE: usize = 8;

struct Slot {
    file: File,
    offset: u32,
    stride: u32,
}

pub(super) struct Ready {
    pub(super) seq: u32,
    pub(super) pts: u64,
    pub(super) pixels: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Probe {
    pub(super) globals: BTreeMap<String, u32>,
    pub(super) serial: u32,
    pub(super) ready: Vec<Ready>,
    slots: BTreeMap<u32, Slot>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            state.globals.insert(interface, name);
        }
    }
}

impl Dispatch<session::WmShareSessionV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &session::WmShareSessionV1,
        event: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            session::Event::Done { serial } => state.serial = serial,
            session::Event::Stopped { reason } => panic!("stream stopped: {reason:?}"),
            _ => {}
        }
    }
}

impl Dispatch<pool::WmSharePoolV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &pool::WmSharePoolV1,
        event: pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            pool::Event::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                ..
            } => {
                state.slots.insert(
                    slot,
                    Slot {
                        file: fd.into(),
                        offset,
                        stride,
                    },
                );
            }
            pool::Event::Ready {
                slot,
                pts_hi,
                pts_lo,
                seq,
                ..
            } => {
                let slot = &state.slots[&slot];
                let mut pixels = vec![0; SIDE * SIDE * 4];
                for (y, row) in pixels
                    .as_chunks_mut::<{ SIDE * 4 }>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let offset = u64::from(slot.offset) + y as u64 * u64::from(slot.stride);
                    slot.file.read_exact_at(row, offset).unwrap();
                }
                state.ready.push(Ready {
                    seq,
                    pts: u64::from(pts_hi) << 32 | u64::from(pts_lo),
                    pixels,
                });
            }
            pool::Event::AllocFailed | pool::Event::CaptureFailed { .. } => {
                panic!("pool failed: {event:?}");
            }
            _ => {}
        }
    }
}
