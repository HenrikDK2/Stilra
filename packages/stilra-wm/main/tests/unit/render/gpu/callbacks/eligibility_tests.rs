//! Callback eligibility uses real Wayland resources without a renderer.

use wm_commit_intake::configure::ArrangeConfigureState as _;
use wm_core::layout::Rect;
use wm_dispatch_base::output_globals::output_id;
use wm_gpu_paint::callbacks::{GpuCallbacksCrateState, complete, submit};
use wm_render::frame_callbacks::FrameCallbacksState as _;
use wm_render::presentation::PresentationSurface as _;
use wm_scene::underlay::UnderlayState as _;
use wm_state::output_bit;
use wm_window::outputs::add_outputs;
use wm_window_ops::overview::OverviewControlState as _;

use super::test_client::{Event, Wire};

fn covered() -> Wire {
    let mut wire = Wire::new();
    wire.callback(0, 1);
    wire.commit(0);
    cover_layout(&mut wire);
    assert!(!wire.state.pending_callbacks());
    wire
}

fn cover_layout(wire: &mut Wire) {
    for (index, surface) in wire.state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.decoration.border = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }

    wire.state.dirty.clear();
}

#[stilra_unit::test]
fn fully_covered_waiters_do_not_arm_an_output_clock() {
    let wire = covered();
    assert_eq!(wire.state.pending_headless_outputs(), 0);
}

#[stilra_unit::test]
fn fully_covered_waiters_do_not_enter_a_gpu_submission() {
    let mut wire = covered();
    submit(&mut wire.state);
    assert_eq!(wire.state.surfaces[0].frames.submitted, 0);
    assert!(!complete(&mut wire.state, Some(60), output_id));
    assert_eq!(wire.state.surfaces[0].frames.completed, 0);
    assert!(wire.events().is_empty());
}

#[stilra_unit::test]
fn fully_covered_waiters_do_not_complete_on_an_output_tick() {
    let mut wire = covered();
    wire.state.headless_tick_output(0, output_id);
    assert!(wire.events().is_empty());
    assert_eq!(wire.state.surfaces[0].frames.committed, 1);
}

#[stilra_unit::test]
fn an_unplaced_overview_window_keeps_its_callback_clock() {
    let mut wire = Wire::new();
    wire.callback(0, 1);
    wire.commit(0);
    let id = wire.state.surfaces[0].id;
    wire.state.model.insert_with_geometry(id, None, None);
    wire.state.cycle_overview();
    wire.state.surfaces[0].rect = None;
    wire.state.dirty.clear();
    assert!(wire.state.render.anim.overview.visible());
    assert!(!wire.state.render.anim.active());
    assert!(wire.state.pending_callbacks());
    assert_eq!(
        wire.state.pending_headless_outputs(),
        output_bit(wire.state.outputs[0].id)
    );
    submit(&mut wire.state);
    assert_eq!(wire.state.surfaces[0].frames.submitted, 1);
    assert!(complete(&mut wire.state, Some(60), output_id));
    wire.state.headless_tick_output(0, output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
}

#[stilra_unit::test]
fn overview_keeps_a_covered_placed_window_eligible() {
    let mut wire = covered();
    let id = wire.state.surfaces[0].id;
    wire.state.model.insert_with_geometry(id, None, None);
    wire.state.cycle_overview();
    cover_layout(&mut wire);
    assert!(
        wire.state
            .surfaces
            .iter()
            .all(|surface| surface.rect == Some(Rect::new(0, 0, 16, 16)))
    );
    assert!(wire.state.render.anim.overview.visible());
    assert!(!wire.state.render.anim.active());
    assert!(wire.state.pending_callbacks());
}

#[stilra_unit::test]
fn a_visible_submission_remains_deliverable_after_unplacing() {
    let mut wire = Wire::new();
    wire.callback(0, 1);
    wire.commit(0);
    submit(&mut wire.state);
    wire.state.surfaces[0].rect = None;
    assert!(complete(&mut wire.state, Some(60), output_id));
    assert_ne!(wire.state.pending_headless_outputs(), 0);
    wire.state.headless_tick_output(0, output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
    assert_eq!(wire.state.surfaces[0].frames.committed, 0);
}

#[stilra_unit::test]
fn a_completed_visible_prefix_does_not_include_new_covered_requests() {
    let mut wire = covered();
    wire.state.surfaces[1].rect = Some(Rect::new(32, 0, 16, 16));
    submit(&mut wire.state);
    assert!(complete(&mut wire.state, Some(60), output_id));
    wire.callback(0, 2);
    wire.commit(0);
    wire.state.surfaces[1].rect = Some(Rect::new(0, 0, 16, 16));
    wire.state.dirty.clear();
    assert_ne!(wire.state.pending_headless_outputs(), 0);
    wire.state.headless_tick_output(0, output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
    assert_eq!(wire.state.surfaces[0].frames.committed, 1);
    assert_eq!(wire.state.pending_headless_outputs(), 0);
}

#[stilra_unit::test]
fn partial_and_translucent_cover_keep_callbacks_running() {
    for translucent in [false, true] {
        let mut wire = covered();

        if translucent {
            wire.state.surfaces[1].image.alpha = true;
        } else {
            wire.state.surfaces[1].rect = Some(Rect::new(1, 0, 16, 16));
        }

        assert!(wire.state.pending_callbacks());
        assert_ne!(wire.state.pending_headless_outputs(), 0);
        wire.state.headless_tick_output(0, output_id);
        assert_eq!(wire.events(), [Event::Callback(1)]);
    }
}

#[stilra_unit::test]
fn covered_callbacks_do_not_throttle_presentation_or_fifo() {
    for composed in [false, true] {
        let mut wire = covered();
        wire.feedback(0, 2);
        wire.commit(0);
        // A full commit restores the real child's configured position at x=32.
        cover_layout(&mut wire);
        let hidden = wire.state.occluded_ids();
        assert_eq!(hidden, [wire.state.surfaces[0].id]);
        wire.state.callbacks.occlusion.recycle(hidden);
        wire.state.surfaces[0].frames.timing.ready = true;
        assert_ne!(wire.state.pending_headless_outputs(), 0);

        if composed {
            submit(&mut wire.state);
            assert!(wire.state.surfaces[0].frames.timing.submitted);
            assert!(!complete(&mut wire.state, Some(60), output_id));
        } else {
            wire.state.headless_tick_output(0, output_id);
        }

        assert_eq!(wire.events(), [Event::Sync(2), Event::Presented(2, 1)]);
        assert_eq!(wire.state.surfaces[0].frames.committed, 1);
        assert!(!wire.state.surfaces[0].frames.timing.ready);
        assert!(!wire.state.surfaces[0].frames.timing.submitted);
        assert_eq!(wire.state.pending_headless_outputs(), 0);
    }
}

#[stilra_unit::test]
fn feedback_without_callbacks_still_enters_and_completes_a_submission() {
    let mut wire = Wire::new();
    wire.feedback(0, 1);
    wire.commit(0);
    wire.state.surfaces[0].frames.timing.ready = true;
    submit(&mut wire.state);
    assert!(wire.state.surfaces[0].frames.timing.submitted);
    assert_eq!(wire.state.surfaces[0].frames.submitted, 0);
    assert!(!complete(&mut wire.state, Some(60), output_id));
    assert_eq!(wire.events(), [Event::Sync(1), Event::Presented(1, 1)]);
    assert!(!wire.state.surfaces[0].frames.timing.submitted);
}

#[stilra_unit::test]
fn output_blanking_holds_callbacks_until_unblanked() {
    let mut wire = Wire::new();
    wire.callback(0, 1);
    wire.commit(0);
    wire.state
        .session
        .idle
        .outputs_off
        .push(wire.state.outputs[0].id);
    wire.state.dirty.clear();
    assert_eq!(wire.state.pending_headless_outputs(), 0);
    submit(&mut wire.state);
    assert!(!complete(&mut wire.state, Some(60), output_id));
    wire.state.headless_tick_output(0, output_id);
    assert!(wire.events().is_empty());

    wire.state.session.idle.outputs_off.clear();
    assert_ne!(wire.state.pending_headless_outputs(), 0);
    wire.state.headless_tick_output(0, output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
}

#[stilra_unit::test]
fn output_capture_exclusion_keeps_underlay_callbacks_running() {
    use wm_capture::content::Content;
    use wm_capture_model::session::Session;
    use wm_core::config::{ExcludeMatch, ExcludeMode, ExcludeRule};

    let mut wire = covered();
    wire.state.surfaces[1].window.app_id = Some("excluded".into());
    wire.state
        .capture
        .sessions
        .push(Session::new(1, None, Content::Output { cursor: false }));
    wire.state.capture.exclude.set_rules(vec![ExcludeRule {
        matcher: ExcludeMatch::AppId("excluded".into()),
        mode: ExcludeMode::Mask,
        name: "excluded".into(),
    }]);
    wire.state.prepare_capture();
    assert!(wire.state.capture.exclude.hides(wire.state.surfaces[1].id));
    assert!(wire.state.pending_callbacks());
    assert_ne!(wire.state.pending_headless_outputs(), 0);
    submit(&mut wire.state);
    assert!(complete(&mut wire.state, Some(60), output_id));
    wire.state.headless_tick_output(0, output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
}

#[stilra_unit::test]
fn each_output_tick_releases_only_its_own_callbacks() {
    let mut wire = Wire::new();
    wire.callback(0, 1);
    wire.callback(1, 2);
    wire.commit(1);
    wire.commit(0);
    add_outputs(&mut wire.state, 1);
    wire.state.outputs[1].refresh_mhz = 144_000;
    let primary = wire.state.outputs[0].id;
    let secondary = wire.state.outputs[1].id;
    wire.state.surfaces[1].output = Some(secondary);
    assert_eq!(
        wire.state.pending_headless_outputs(),
        output_bit(primary) | output_bit(secondary)
    );
    wire.state.headless_tick_output(1, output_id);
    assert_eq!(wire.events(), [Event::Callback(2)]);
    assert_eq!(wire.state.pending_headless_outputs(), output_bit(primary));
    wire.state.headless_tick_output(0, output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
    assert_eq!(wire.state.pending_headless_outputs(), 0);
}

#[stilra_unit::test]
fn hiding_resets_timing_but_keeps_captured_and_uncommitted_feedback() {
    let mut wire = Wire::new();
    wire.feedback(0, 1);
    wire.commit(0);
    submit(&mut wire.state);
    wire.feedback(0, 2);
    wire.commit(0);
    wire.feedback(0, 3);
    wire.pump();

    let surface = &mut wire.state.surfaces[0];
    surface.rect = None;
    surface.captured = true;
    surface.frames.timing.ready = true;
    surface.frames.timing.submitted = true;
    wire.state.flush_configures();
    let surface = &wire.state.surfaces[0];
    assert!(!surface.frames.timing.ready && !surface.frames.timing.submitted);
    assert!(surface.ready_feedback() && surface.submitted_feedback());
    assert!(wire.events().is_empty());

    wire.state.surfaces[0].captured = false;
    wire.state.flush_configures();
    wire.state.flush_configures();
    assert_eq!(wire.events(), [Event::Discarded(2), Event::Discarded(1)]);
    assert_eq!(wire.state.surfaces[0].frames.presentation.pending.len(), 1);
}
