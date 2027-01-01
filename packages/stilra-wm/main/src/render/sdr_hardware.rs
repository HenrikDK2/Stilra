//! The SDR output stage on the CRTC (`kms-hw-gamma`): brightness, night light and ICC
//! tuning become `GAMMA_LUT` (with `DEGAMMA_LUT` + `CTM` when channels mix), so the
//! GPU tune pass stops and direct scanout, overlays and cursor-only flips stay open.
//!
//! The backend publishes its CRTC [`Caps`]; this module turns the software stage into
//! [`Pending`] tables. The backend applies them before composing: a configuration change
//! is validated with a TEST_ONLY commit first, night-light fade steps are not. Applied
//! tables park the software stage ([`SdrOutput`]) here, so fades and fallbacks keep it;
//! a refusal or tables the hardware cannot express keep the shader. Captures read the
//! untuned composed image either way.

use super::sdr_output::SdrOutput;
use crate::output::output_scale::mixed_hdr;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::State;
pub(crate) use wm_kms::sdr_lut::Caps;
pub(crate) use wm_view_model::sdr_stage::Pending;
pub(crate) use wm_view_model::sdr_stage::SdrHardware;

#[cfg(feature = "unit-tests")]
mod tests;

/// The backend's CRTC color properties: a new session starts from bypass tables, so the
/// shader comes back until the tables are applied again.
pub(crate) fn set_caps(state: &mut State, caps: Option<Caps>) {
    unpark(state);
    let hardware = &mut state.render.sdr_hardware;
    hardware.caps = caps;
    hardware.active = false;
    hardware.pending = None;
    hardware.refused = None;
    offer(state, true);
}

/// Puts the software stage back, as configuration starts from it.
pub(crate) fn unpark(state: &mut State) {
    if let Some(parked) = state.render.sdr_hardware.parked.take() {
        state.render.sdr_output.get_or_insert(parked);
        state.dirty.add(state.drawn_area());
    }
}

/// Offers the current software stage to the CRTC; `changed` asks for a TEST_ONLY.
pub(crate) fn offer(state: &mut State, changed: bool) {
    // opt-switch: owner=lead since=2026-12-17 hw-only
    if !stilra_sys::opt!("kms-hw-gamma") {
        return;
    }

    let hardware = &state.render.sdr_hardware;
    let Some(caps) = hardware.caps else {
        return;
    };

    let eligible = state.render.output_color.is_none() && !mixed_hdr(state);
    let software = state
        .render
        .sdr_output
        .as_deref()
        .or(hardware.parked.as_deref());
    let tables = software
        .filter(|_| eligible)
        .filter(|stage| {
            hardware
                .refused
                .as_ref()
                .is_none_or(|key| !stage.is_config(key))
        })
        .and_then(|stage| stage.hardware_tables(caps));

    let active = hardware.active;
    let pending = match tables {
        Some(tables) => Some(Pending {
            tables: Some(tables),
            test: changed
                || !active
                || hardware
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.test),
        }),
        None => {
            unpark(state);
            active.then_some(Pending {
                tables: None,
                test: false,
            })
        }
    };
    state.render.sdr_hardware.pending = pending;
}

/// Tables the backend should commit now.
pub(crate) fn take_pending(state: &mut State) -> Option<Pending> {
    state.render.sdr_hardware.pending.take()
}

/// The backend set `pending` into its next commit (`Ok`) or the TEST_ONLY refused it.
pub(crate) fn applied(state: &mut State, pending: &Pending, result: Result<(), String>) {
    let hardware = &mut state.render.sdr_hardware;

    match result {
        Ok(()) => {
            hardware.active = pending.tables.is_some();

            if hardware.active {
                stilra_sys::opt_active!("kms-hw-gamma");

                if let Some(stage) = state.render.sdr_output.take() {
                    state.render.sdr_hardware.parked = Some(stage);
                }
            } else {
                unpark(state);
            }
        }
        Err(reason) => {
            stilra_log::warn!(
                "kms",
                "CRTC color tables refused, keeping the shader: {reason}"
            );
            unpark(state);
            let hardware = &mut state.render.sdr_hardware;
            hardware.refused = state.render.sdr_output.as_deref().map(SdrOutput::config);
            hardware.pending = hardware.active.then_some(Pending {
                tables: None,
                test: false,
            });
        }
    }

    state.dirty.add(state.drawn_area());
}

/// A configuration change that must wait (a modeset frame): offered again next frame.
pub(crate) fn defer(state: &mut State, pending: Pending) {
    state.render.sdr_hardware.pending.get_or_insert(pending);
}

/// Rolls back an `applied` update whose atomic commit failed, restoring the prior
/// hardware-LUT active flag and shader stage before re-queueing `pending`.
pub(crate) fn rollback(state: &mut State, prev_active: bool, pending: Pending) {
    state.render.sdr_hardware.active = prev_active;
    if !prev_active {
        unpark(state);
    } else if let Some(stage) = state.render.sdr_output.take() {
        state.render.sdr_hardware.parked = Some(stage);
    }
    defer(state, pending);
    state.dirty.add(state.drawn_area());
}

/// The simulated display (`--kms-fake clock`) with `WM_TEST_KMS_GAMMA_LUT=SIZE`: a CRTC
/// with SIZE-entry tables and a CTM that accepts every TEST_ONLY.
pub(crate) fn simulate(state: &mut State, size: Option<u32>) {
    let Some(size) = size else {
        return;
    };

    if state.render.sdr_hardware.caps.is_none() {
        let caps = Caps {
            gamma: size,
            degamma: Some(size),
            ctm: true,
        };
        set_caps(state, Some(caps));
    }

    if let Some(pending) = take_pending(state) {
        applied(state, &pending, Ok(()));
    }
}

/// `WM_TEST_KMS_GAMMA_LUT` of the simulated display: the table size, 2 to 65536.
pub(crate) fn simulated_size() -> Option<u32> {
    stilra_sys::test_string!("WM_TEST_KMS_GAMMA_LUT")
        .and_then(|value| value.parse().ok())
        .filter(|size| (2..=65_536).contains(size))
}
