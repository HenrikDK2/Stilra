//! CRTC `GAMMA_LUT`, `DEGAMMA_LUT` and `CTM` blobs carrying the SDR output stage
//! (`kms-hw-gamma`, see `render::sdr_hardware`). A configuration change is tested alone
//! with TEST_ONLY; accepted values ride in the flip and initial requests, so they land
//! with the first untuned frame and survive later modesets.

use super::{Head, plan::Plan};
use crate::render::sdr_hardware::{self, Caps, Pending};
use crate::state::State;
use stilra_sys_display::drm;

pub(super) struct CrtcColor {
    caps: Caps,
    card: drm::Card,
    crtc: u32,
    /// `GAMMA_LUT`, `DEGAMMA_LUT` and `CTM`, the last two when present.
    props: [Option<drm::ScalarProperty>; 3],
    /// Blobs the requests reference now.
    blobs: Vec<u32>,
    /// `caps` reached `State`.
    published: bool,
    /// The CRTC shows non-bypass tables.
    active: bool,
    /// `(prev_active, pending)` written to the atomic request but not yet committed.
    staged: Option<(bool, Pending)>,
}

impl CrtcColor {
    pub(super) fn new(plan: &Plan) -> Option<Self> {
        let props = plan.card.properties(plan.crtc, drm::CRTC).ok()?;
        let caps = Caps::of(&props)?;
        let scalar = |key: &str| {
            let id = props.get(key).filter(|p| p.id != 0)?.id;
            plan.card.scalar_property(id).ok()
        };

        Some(Self {
            caps,
            card: plan.card.clone(),
            crtc: plan.crtc,
            props: [scalar("GAMMA_LUT"), scalar("DEGAMMA_LUT"), scalar("CTM")],
            blobs: Vec::new(),
            published: false,
            active: false,
            staged: None,
        })
        .filter(|color| color.props[0].is_some())
    }

    /// Creates the blobs of `pending` (or bypass), validates them when asked and sets
    /// them into `requests`. A refusal leaves the requests untouched.
    fn apply(
        &mut self,
        pending: &Pending,
        requests: [&mut drm::AtomicRequest; 2],
    ) -> Result<(), String> {
        let bytes = pending.tables.as_ref().map(|tables| {
            [
                Some(tables.gamma_bytes()),
                tables.degamma_bytes(),
                tables.ctm_bytes(),
            ]
        });
        let mut created = Vec::new();
        let mut values = [0u64; 3];

        for (index, data) in bytes.into_iter().flatten().enumerate() {
            let Some(data) = data else { continue };
            match self.card.create_blob(&data) {
                Ok(id) => {
                    created.push(id);
                    values[index] = id.into();
                }
                Err(error) => {
                    self.destroy(&created);
                    return Err(format!("blob ({error})"));
                }
            }
        }

        if pending.test {
            let mut request = self.card.atomic_request();
            let tested = self
                .set(&mut request, values)
                .and_then(|()| request.commit(drm::TEST_ONLY, 0));

            if let Err(error) = tested {
                self.destroy(&created);
                return Err(format!("TEST_ONLY ({error})"));
            }
        }

        for request in requests {
            if let Err(error) = self.set(request, values) {
                // The requests may hold the new ids now: keep them alive with the old.
                self.blobs.extend(created);
                return Err(format!("request ({error})"));
            }
        }

        let old = std::mem::replace(&mut self.blobs, created);
        self.destroy(&old);
        self.active = pending.tables.is_some();
        Ok(())
    }

    fn set(&self, request: &mut drm::AtomicRequest, values: [u64; 3]) -> std::io::Result<()> {
        for (prop, value) in self.props.iter().zip(values) {
            if let Some(prop) = prop {
                request.set(self.crtc, prop, value)?;
            }
        }
        Ok(())
    }

    /// Bypass tables on the CRTC itself, for the console or the next session; the
    /// requests keep the blobs so a resume shows the tuning again.
    pub(super) fn release(&self) -> std::io::Result<()> {
        if !self.active {
            return Ok(());
        }

        let mut request = self.card.atomic_request();
        self.set(&mut request, [0; 3])?;
        request.commit(0, 0)
    }

    fn destroy(&self, ids: &[u32]) {
        for &id in ids {
            let _ = self.card.destroy_blob(id);
        }
    }
}

impl Drop for CrtcColor {
    fn drop(&mut self) {
        self.destroy(&self.blobs);
    }
}

impl Head<'_> {
    /// Applies pending SDR tables before the frame composes. A modeset frame takes only
    /// fade steps; a configuration change waits for the next flip, with bypass tables
    /// meanwhile so the shader alone tunes the modeset frame.
    pub(super) fn sync_crtc_color(&mut self, state: &mut State) -> Result<(), String> {
        let Some(color) = &mut self.crtc_color else {
            return Ok(());
        };

        if !color.published {
            color.published = true;
            sdr_hardware::set_caps(state, Some(color.caps));
        }

        let Some(mut pending) = sdr_hardware::take_pending(state) else {
            return Ok(());
        };

        if self.modeset && pending.test {
            sdr_hardware::defer(state, pending);

            if !color.active {
                return Ok(());
            }

            pending = Pending {
                tables: None,
                test: false,
            };
        }

        let prev_active = color.active;
        let staged = apply_for_frame(state, pending, |pending| {
            color.apply(pending, [&mut self.flip, &mut self.initial])
        })?;
        if let Some(pending) = staged {
            color.staged = Some((prev_active, pending));
        }

        Ok(())
    }

    /// Finalizes or rolls back a staged CRTC LUT update after an atomic commit.
    pub(super) fn commit_crtc_color(&mut self, state: &mut State, ok: bool) {
        if let Some(color) = &mut self.crtc_color {
            color.committed(state, ok);
        }
    }
}

/// Stages the bypass with the same frame that starts using software tuning.
fn apply_for_frame(
    state: &mut State,
    mut pending: Pending,
    mut set: impl FnMut(&Pending) -> Result<(), String>,
) -> Result<Option<Pending>, String> {
    if let Err(reason) = set(&pending) {
        if pending.tables.is_none() {
            sdr_hardware::defer(state, pending);
            return Err(reason);
        }

        sdr_hardware::applied(state, &pending, Err(reason));
        let Some(bypass) = sdr_hardware::take_pending(state) else {
            return Ok(None);
        };

        if let Err(reason) = set(&bypass) {
            sdr_hardware::defer(state, bypass);
            return Err(reason);
        }

        pending = bypass;
    }

    sdr_hardware::applied(state, &pending, Ok(()));
    Ok(Some(pending))
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn refusal_bypasses_the_previously_active_tables_before_using_software() {
    use crate::render::sdr_output;
    use wm_core::config::ColorTuning;

    let (harness, _socket) = crate::testing::PassHarness::new(false);
    let mut state = harness.into_parts().1;
    sdr_hardware::set_caps(
        &mut state,
        Some(Caps {
            gamma: 1024,
            degamma: None,
            ctm: false,
        }),
    );
    let tune = |state: &mut State, brightness| {
        sdr_output::configure(
            state,
            &ColorTuning {
                brightness,
                ..Default::default()
            },
        );
        sdr_hardware::take_pending(state).unwrap()
    };
    let original = tune(&mut state, 60);
    sdr_hardware::applied(&mut state, &original, Ok(()));
    let updated = tune(&mut state, 75);
    let mut calls = Vec::new();
    let staged = apply_for_frame(&mut state, updated, |pending| {
        calls.push(pending.tables.is_some());
        if pending.tables.is_some() {
            Err("TEST_ONLY refused".into())
        } else {
            Ok(())
        }
    })
    .unwrap()
    .unwrap();

    assert_eq!(calls, [true, false]);
    assert!(staged.tables.is_none());
    assert!(!state.render.sdr_hardware.active());
    assert!(state.render.sdr_output.is_some());
}

impl CrtcColor {
    pub(super) fn committed(&mut self, state: &mut State, ok: bool) {
        if let Some((prev_active, pending)) = self.staged.take()
            && !ok
        {
            self.active = prev_active;
            sdr_hardware::rollback(state, prev_active, pending);
        }
    }
}
