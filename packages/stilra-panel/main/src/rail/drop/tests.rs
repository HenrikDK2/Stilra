#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
use super::*;
use crate::{
    Content,
    tests::wayland::{OUTPUT, Panel},
};
use wayland_client::{
    Proxy,
    protocol::{wl_data_device as device, wl_data_offer as offer},
};
const OFFER: u32 = 0xff00_0000;

fn attached() -> Panel {
    let mut panel = Panel::new();
    panel
        .state
        .setup_dock_drop(
            &mut panel.runtime,
            &panel.globals,
            Some(crate::config::DockMotion::Immediate),
        )
        .unwrap();
    panel.seat(9);
    panel
}

#[test]
fn seat_return_rebinds_data_devices() {
    let mut p = attached();
    let device = |p: &Panel| {
        p.state
            .dock_drop
            .as_ref()
            .unwrap()
            .device
            .as_ref()
            .map(|d| d.id())
    };
    let first = device(&p).unwrap();
    assert!(p.state.text_clipboard.is_some());
    assert!(p.state.desktop.attached_seat().is_some());

    p.remove(9);
    assert!(device(&p).is_none());
    assert!(p.state.text_clipboard.is_none());
    assert!(p.state.desktop.attached_seat().is_none());
    p.seat(11);
    assert_ne!(device(&p).unwrap(), first);
    assert!(p.state.text_clipboard.is_some());
    assert_eq!(p.state.desktop.attached_seat(), p.state.seat.wl_seat());
}

fn drop_after_motion(start: i32, end: i32, writable: bool, expected: Option<usize>) {
    let mut p = attached();
    let mut content = Content::isolated();
    content.config.dock_motion = crate::config::DockMotion::Immediate;
    let state = &mut p.state;
    let mut screen = crate::tests::dock();
    let top = screen.rail.as_ref().unwrap().dock_top;
    let surface = state.compositor.create_surface(&state.text_queue, ());
    screen.surface = Some(surface.clone());
    *state.screens.get_mut(OUTPUT).unwrap() = screen;

    let drop = state.dock_drop.as_mut().unwrap();
    let device = drop.device.as_ref().unwrap().id().protocol_id();
    drop.source = Some((
        drop.manager
            .create_data_source(&state.text_queue, protocol::Source),
        "new".into(),
    ));
    p.send(device, device::EVT_DATA_OFFER_OPCODE, &[OFFER]);
    let mime = format!("{DOCK_TILE}\0");
    let mut bytes = mime.as_bytes().to_vec();
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    let mut offer = vec![mime.len() as u32];
    offer.extend(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_ne_bytes),
    );
    p.send(OFFER, offer::EVT_OFFER_OPCODE, &offer);
    p.send(OFFER, offer::EVT_ACTION_OPCODE, &[1]);

    let y = |offset: i32| ((top + offset) * 256) as u32;
    p.send(
        device,
        device::EVT_ENTER_OPCODE,
        &[1, surface.id().protocol_id(), 36 * 256, y(start), OFFER],
    );
    p.dispatch();
    p.state.advance_dock_drop(
        &mut content,
        writable.then_some(Path::new("panel.conf")),
        10,
    );
    let initial = p.state.dock_drop.as_ref().unwrap().hover.as_ref().unwrap();
    assert_eq!(initial.accepted, writable && start >= 0);

    p.requests(OFFER);
    p.send(device, device::EVT_MOTION_OPCODE, &[2, 36 * 256, y(end)]);
    p.send(device, device::EVT_DROP_OPCODE, &[]);
    p.dispatch();
    let requests = p.requests(OFFER);
    let mut expected_requests = Vec::new();
    if (writable && start >= 0) != expected.is_some() {
        expected_requests.push(offer::REQ_ACCEPT_OPCODE);
        assert_eq!(requests[0].1[1] > 0, expected.is_some());
    }

    if expected.is_some() {
        expected_requests.push(offer::REQ_FINISH_OPCODE);
    }

    expected_requests.push(offer::REQ_DESTROY_OPCODE);
    assert_eq!(
        requests.iter().map(|r| r.0).collect::<Vec<_>>(),
        expected_requests
    );
    let ready = &p.state.dock_drop.as_ref().unwrap().ready;
    assert_eq!(ready.is_some(), expected.is_some());
    let screen = p.state.screens.get_mut(OUTPUT).unwrap();
    screen.sample_dock_gap(monotonic_ns());
    if let Some(slot) = expected {
        let (placement, key) = ready.as_ref().unwrap();
        assert_eq!(key, "new");
        assert_eq!(placement.before.as_deref(), (slot == 0).then_some("app"));
        assert_eq!(
            screen.dock_preview.gap.offset(0),
            if slot == 0 {
                crate::rail::widgets::TILE_PITCH
            } else {
                0
            }
        );
    } else {
        assert!(screen.dock_preview.gap.idle());
    }
}
#[test]
fn drop_after_motion_into_dock() {
    drop_after_motion(-20, 0, true, Some(0));
}
#[test]
fn drop_after_motion_out_rejects_offer() {
    drop_after_motion(0, -20, true, None);
}
#[test]
fn drop_after_motion_settles_at_last_slot() {
    drop_after_motion(0, 48, true, Some(1));
}

#[test]
fn drop_after_motion_without_config() {
    drop_after_motion(-20, 0, false, None);
}
