//! A share waits for the frames of the monitors it shows, and for no others.

use super::NEW;
use super::NON_WINDOW_SOURCES;
use super::OLD;
use super::client::Harness;
use super::client::Source;
use super::events::SIDE;
use crate::capture::FlushCaptures as _;
use crate::output::outputs::add_outputs;
use crate::render::views::ViewsState as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::PixelStorage;
use crate::state::access::AccessState as _;
use wm_core::layout::Rect;

const LEFT: usize = 0;
const RIGHT: usize = 1;

impl Harness {
    /// Adds a monitor to the right; each is drawn by itself from now on. The left one shows
    /// `left` and the right one `right`.
    fn split(&mut self, left: [u8; 4], right: [u8; 4]) {
        let state = self.state_mut();
        let side = SIDE as i32;
        add_outputs(state, 1);
        state.outputs[RIGHT].canvas = Rect::new(side, 0, side, side);
        state.w = 2 * side;
        state.frame = PixelStorage::new(2 * SIDE * SIDE * 4);

        for row in state.frame.as_chunks_mut::<4>().0.chunks_mut(2 * SIDE) {
            row[..SIDE].fill(left);
            row[SIDE..].fill(right);
        }

        let ids: Vec<u32> = state.outputs.iter().map(|output| output.id).collect();
        state.split_views(&ids);
        state.dirty.clear();
        self.animate(&[]);
    }

    /// Only the monitors `moving` still have something to draw.
    fn animate(&mut self, moving: &[usize]) {
        let state = self.state_mut();

        for index in 0..state.outputs.len() {
            let output = state.outputs[index].id;
            state.in_view(output, |state| {
                state.dirty.clear();
                if moving.contains(&index) {
                    state.dirty.add(state.drawn_area());
                }
            });
        }
    }

    /// The end of a loop pass; returns how many frames the client was given so far.
    fn pass(&mut self) -> u32 {
        self.state_mut().flush_capture();
        self.finish_copy();
        self.state_mut().capture.streams[0].seq
    }
}

/// A share of a window that covers `rect`, with both monitors drawn by themselves.
fn window_share(rect: Option<Rect>) -> Harness {
    let mut harness = Harness::new();
    let _objects = harness.open(Source::Toplevel);
    let surface = &mut harness.state_mut().surfaces[0];
    let mut pixels = PixelStorage::new(SIDE * SIDE * 4);
    pixels.as_chunks_mut::<4>().0.fill(NEW);
    surface.image.pixels = pixels;
    surface.rect = rect;
    harness.split(OLD, OLD);
    harness
}

fn at(x: usize) -> Option<Rect> {
    Some(Rect::new(x as i32, 0, SIDE as i32, SIDE as i32))
}

#[stilra_unit::test]
fn a_share_of_a_quiet_monitor_gets_its_frame_beside_a_moving_one() {
    for source in NON_WINDOW_SOURCES {
        let mut harness = Harness::new();
        let _objects = harness.open(source);
        harness.split(NEW, OLD);
        harness.animate(&[RIGHT]);

        assert_eq!(harness.pass(), 1, "{source:?}");
        assert_eq!(harness.last_ready_pixels(), NEW.repeat(SIDE * SIDE));
    }
}

#[stilra_unit::test]
fn a_share_waits_for_the_frame_of_its_own_monitor() {
    for source in NON_WINDOW_SOURCES {
        let mut harness = Harness::new();
        let _objects = harness.open(source);
        harness.split(NEW, OLD);

        for moving in [&[LEFT][..], &[LEFT, RIGHT]] {
            harness.animate(moving);
            assert_eq!(harness.pass(), 0, "{source:?} beside {moving:?}");
        }

        harness.animate(&[]);
        assert_eq!(harness.pass(), 1, "{source:?}");
    }
}

#[stilra_unit::test]
fn a_share_waits_for_damage_that_no_monitor_was_given_yet() {
    let mut harness = Harness::new();
    let _objects = harness.open(Source::Output);
    harness.split(NEW, OLD);
    harness.state_mut().dirty.add(Rect::new(0, 0, 1, 1));
    assert_eq!(harness.pass(), 0);
}

#[stilra_unit::test]
fn a_share_of_a_window_waits_only_for_the_monitors_it_is_on() {
    for (place, monitors) in [
        (at(0), &[LEFT][..]),
        (at(SIDE), &[RIGHT]),
        (at(SIDE / 2), &[LEFT, RIGHT]),
        // On a workspace that no monitor shows.
        (None, &[]),
    ] {
        for moving in [LEFT, RIGHT] {
            let mut harness = window_share(place);
            harness.animate(&[moving]);
            let waits = monitors.contains(&moving);
            let shown = format!("{monitors:?} beside {moving}");
            assert_eq!(harness.pass(), u32::from(!waits), "{shown}");

            harness.animate(&[]);
            assert_eq!(harness.pass(), 1, "{shown}");
            assert_eq!(harness.last_ready_pixels(), NEW.repeat(SIDE * SIDE));
        }
    }
}

#[stilra_unit::test]
fn with_one_monitor_every_share_waits_for_the_frame() {
    for source in Source::ALL {
        let mut harness = Harness::new();
        let _objects = harness.open(source);
        let whole = harness.state_mut().bounds();
        harness.state_mut().dirty.add(whole);
        assert_eq!(harness.pass(), 0, "{source:?}");
    }
}
