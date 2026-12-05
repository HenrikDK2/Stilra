//! Test API of the fake wm's capture side: frames into armed slots and wm
//! initiated session events, callable between `Flow::until` steps.
#![allow(dead_code, reason = "each flow uses a different subset")]

use super::{
    wm::{FakeWm, protocol::wm_share_session_v1},
    wm_capture::{Constraints, FRAME_INTERVAL_NS, LivePool, Rect, SessionRecord},
    wm_requests::negotiate,
    wm_session::{BYTES_PER_PIXEL, fail_armed},
};

use std::{
    io::{Seek, Write},
    os::{fd::AsFd, unix::fs::FileExt},
};

/// More damage rectangles than this are sent as one bounding box.
const MAX_DAMAGE_EVENTS: usize = 16;

/// One frame the fake wm writes into the oldest armed slot.
#[derive(Clone, Debug)]
pub struct FrameSpec {
    pub damage: Vec<Rect>,
    /// Content rectangle in buffer pixels.
    pub crop: Rect,
    /// Pixel value written over every crop row.
    pub fill: u32,
}

impl FakeWm {
    pub fn sessions(&self) -> &[SessionRecord] {
        &self.state.capture.sessions
    }

    pub fn session(&self, index: usize) -> &SessionRecord {
        &self.state.capture.sessions[index]
    }

    /// Armed slots of the session's current pool, oldest first.
    pub fn armed(&self, index: usize) -> &[u32] {
        &self.session(index).armed
    }

    /// Fills the oldest armed slot, sends its damage and ready; returns the
    /// slot.
    pub fn produce(&mut self, index: usize, frame: FrameSpec) -> u32 {
        let capture = &mut self.state.capture;
        let record = &mut capture.sessions[index];
        let link = &mut capture.links[index];
        let pool = link.pool.as_ref().expect("session has a pool");

        assert!(
            !record.armed.is_empty(),
            "session {index} has no armed slot"
        );

        let slot = record.armed.remove(0);

        write_frame(pool, slot, frame.crop, frame.fill);

        let damage = if frame.damage.len() > MAX_DAMAGE_EVENTS {
            vec![Rect::bounding(&frame.damage)]
        } else {
            frame.damage
        };

        for rect in damage {
            pool.resource
                .damage(rect.x, rect.y, rect.width, rect.height);
        }

        capture.clock_ns += FRAME_INTERVAL_NS;
        link.seq += 1;

        let pts_hi = (capture.clock_ns >> 32) as u32;
        let pts_lo = capture.clock_ns as u32;
        let crop = frame.crop;

        pool.resource.ready(
            slot,
            crop.x,
            crop.y,
            crop.width,
            crop.height,
            pts_hi,
            pts_lo,
            link.seq,
        );
        self.flush();

        slot
    }

    pub fn cursor_image(&mut self, index: usize) {
        let mut file = stilra_sys::memory::anonymous_file().unwrap();
        file.write_all(&[255; 4]).unwrap();
        file.rewind().unwrap();
        stilra_sys::memory::seal(&file).unwrap();
        self.state.capture.links[index]
            .resource
            .cursor_image(file.as_fd(), 1, 1, 0, 0, 1);
    }

    pub fn cursor_move(&mut self, index: usize, x: i32, y: i32) {
        self.state.capture.links[index].resource.cursor(x, y, 1);
        self.flush();
    }

    /// wm ends the session: pending captures fail stale, then `stopped`.
    pub fn stop_session(&mut self, index: usize, reason: u32) {
        let capture = &mut self.state.capture;
        let record = &mut capture.sessions[index];
        let link = &mut capture.links[index];
        let reason = wm_share_session_v1::Reason::try_from(reason).expect("known reason");

        fail_armed(record, link);
        link.inert = true;
        link.resource.stopped(reason);
        self.flush();
    }

    /// Sends a `wm_share_session_v1.state` value.
    pub fn send_state(&mut self, index: usize, state: u32) {
        let state = wm_share_session_v1::State::try_from(state).expect("known state");

        self.state.capture.links[index].resource.state(state);
        self.flush();
    }

    pub fn send_stop_viewer(&mut self, index: usize, viewer_id: u32) {
        self.state.capture.links[index]
            .resource
            .stop_viewer(viewer_id);
        self.flush();
    }

    /// Sends a new negotiation sequence with the next serial; the current
    /// pool keeps working until the portal replaces it. `constraints` also
    /// become the default of later sessions.
    pub fn renegotiate(&mut self, index: usize, constraints: Constraints) {
        let capture = &mut self.state.capture;

        capture.config.constraints = constraints;
        negotiate(&mut capture.links[index], &capture.config);
        self.flush();
    }

    /// Sends a new negotiation sequence offering `extra` formats after
    /// XRGB8888 (later sessions too).
    pub fn renegotiate_formats(&mut self, index: usize, extra: Vec<u32>) {
        let capture = &mut self.state.capture;

        capture.config.extra_formats = extra;
        negotiate(&mut capture.links[index], &capture.config);
        self.flush();
    }
}

/// Writes `fill` over the crop rows of `slot`.
fn write_frame(pool: &LivePool, slot: u32, crop: Rect, fill: u32) {
    assert!(
        crop.x + crop.width <= pool.width && crop.y + crop.height <= pool.height,
        "crop {crop:?} outside the {}x{} pool",
        pool.width,
        pool.height,
    );

    let slot_file = &pool.files[slot as usize];
    let row_bytes: Vec<u8> = std::iter::repeat_n(fill.to_ne_bytes(), crop.width as usize)
        .flatten()
        .collect();

    for y in crop.y..crop.y + crop.height {
        let offset = u64::from(y) * u64::from(pool.stride) + u64::from(crop.x * BYTES_PER_PIXEL);

        slot_file.write_all_at(&row_bytes, offset).unwrap();
    }
}
