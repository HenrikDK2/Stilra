//! Validate event ordering and retain the portal's real shared memory slots.

use super::*;
use stilra_share_protocol::client::{
    wm_share_consent_v1::WmShareConsentV1, wm_share_pool_v1 as pool,
    wm_share_session_v1 as session, wm_share_v1 as share,
};
use wayland_client::{
    Dispatch, QueueHandle, delegate_noop, event_created_child,
    protocol::{wl_callback, wl_registry},
};
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_v1 as lock;

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wm_share_v1" => state.manager = Some(registry.bind(name, version.min(2), qh, ())),
                "ext_session_lock_manager_v1" => {
                    state.lock_manager = Some(registry.bind(name, 1, qh, ()))
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WmShareV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WmShareV1,
        event: share::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        assert!(
            !matches!(event, share::Event::ConsentRequest { .. }),
            "the private portal needs no direct-capture consent"
        );
    }

    event_created_child!(State, WmShareV1, [share::EVT_CONSENT_REQUEST_OPCODE => (WmShareConsentV1, ())]);
}

impl Dispatch<WmShareSessionV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &WmShareSessionV1,
        event: session::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let stream = &mut state.streams[*index];
        match event {
            session::Event::Constraints {
                max_width,
                max_height,
                ..
            } => stream.max = (max_width, max_height),
            session::Event::Done { serial } => stream.serial = serial,
            session::Event::State { state } => {
                stream.shown = state.into();
                stream.events.push("state");
            }
            session::Event::Stopped { reason } => panic!("unexpected stopped session: {reason:?}"),
            _ => {}
        }
    }
}

impl Dispatch<WmSharePoolV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &WmSharePoolV1,
        event: pool::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let stream = &mut state.streams[*index];
        match event {
            pool::Event::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            } => {
                assert!(!stream.allocated, "slots precede pool done");
                let map = SharedMapping::read_only(&fd, size as usize).expect("map memfd slot");
                stream.slots.insert(
                    slot,
                    Slot {
                        map,
                        offset: offset as usize,
                        stride: stride as usize,
                    },
                );
            }
            pool::Event::Done {
                width,
                height,
                fourcc,
                ..
            } => {
                assert_eq!(fourcc, u32::from_le_bytes(*b"XR24"));
                assert_eq!(stream.slots.len(), 2);
                stream.size = (width, height);
                stream.allocated = true;
            }
            pool::Event::Damage { width, height, .. } => {
                assert!(width > 0 && height > 0);
                stream.damage = true;
            }
            pool::Event::Ready {
                slot,
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                pts_hi,
                pts_lo,
                seq,
            } => {
                assert!(
                    stream.allocated && stream.damage,
                    "pool done and damage precede ready"
                );
                stream.damage = false;
                stream.events.push("ready");
                stream.ready.push_back(Ready {
                    slot,
                    crop: [crop_x, crop_y, crop_width, crop_height],
                    pts: u64::from(pts_hi) << 32 | u64::from(pts_lo),
                    seq,
                });
            }
            pool::Event::AllocFailed | pool::Event::CaptureFailed { .. } => {
                panic!("portal delivery failed: {event:?}")
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u32> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        sync: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.synced = *sync;
    }
}

impl Dispatch<ExtSessionLockV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtSessionLockV1,
        event: lock::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            lock::Event::Locked => state.locked = true,
            lock::Event::Finished => panic!("the session lock was rejected"),
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WmShareSourceV1);
delegate_noop!(State: ignore WmShareConsentV1);
delegate_noop!(State: ignore ExtSessionLockManagerV1);
