//! CRTC `GAMMA_LUT`, `DEGAMMA_LUT` and `CTM` blobs carrying the SDR output stage
//! (`kms-hw-gamma`, see `render::sdr_hardware`). A configuration change is tested alone
//! with TEST_ONLY; accepted values ride in the flip and initial requests, so they land
//! with the first untuned frame and survive later modesets.

use super::head::Head;
use std::io;
use stilra_sys_display::drm;
use wm_gpu_paint::sdr_hardware;
use wm_gpu_paint::sdr_hardware::Caps;
use wm_gpu_paint::sdr_hardware::Pending;
use wm_kms_plan::plan::Plan;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;

pub struct CrtcColor {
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
    /// Do not try another color update until the repaint timer fires.
    retry_at: Option<u64>,
}

enum StageError {
    Refused(String),
    Retry(String),
}

impl StageError {
    fn test(error: io::Error) -> Self {
        let reason = format!("TEST_ONLY ({error})");
        match error.kind() {
            io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported => Self::Refused(reason),
            _ => Self::Retry(reason),
        }
    }

    fn reason(self) -> String {
        match self {
            Self::Refused(reason) | Self::Retry(reason) => reason,
        }
    }
}

impl CrtcColor {
    pub fn new(plan: &Plan) -> Option<Self> {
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
            retry_at: None,
        })
        .filter(|color| color.props[0].is_some())
    }

    /// Creates the blobs of `pending` (or bypass), validates them when asked and sets
    /// them into `requests`. A refusal leaves the requests untouched.
    fn apply(
        &mut self,
        pending: &Pending,
        requests: [&mut drm::AtomicRequest; 2],
    ) -> Result<(), StageError> {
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
                    return Err(StageError::Retry(format!("blob ({error})")));
                }
            }
        }

        if pending.test {
            let mut request = self.card.atomic_request();
            let tested = self
                .set(&mut request, values)
                .map_err(|error| StageError::Retry(format!("test request ({error})")))
                .and_then(|()| request.commit(drm::TEST_ONLY, 0).map_err(StageError::test));

            if let Err(error) = tested {
                self.destroy(&created);
                return Err(error);
            }
        }

        let [flip, initial] = requests;
        let mut next_flip = flip.clone();
        let mut next_initial = initial.clone();
        if let Err(error) = self
            .set(&mut next_flip, values)
            .and_then(|()| self.set(&mut next_initial, values))
        {
            self.destroy(&created);
            return Err(StageError::Retry(format!("request ({error})")));
        }

        *flip = next_flip;
        *initial = next_initial;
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
    pub fn release(&self) -> std::io::Result<()> {
        if !self.active {
            return Ok(());
        }

        let mut request = self.card.atomic_request();
        self.set(&mut request, [0; 3])?;
        request.commit(0, 0)
    }

    fn destroy(&self, ids: &[u32]) {
        for &id in ids {
            if let Err(error) = self.card.destroy_blob(id) {
                stilra_log::debug!("output", "destroy colour blob: {error}");
            }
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
    pub fn sync_crtc_color(&mut self, state: &mut State) -> bool {
        let Some(color) = &mut self.crtc_color else {
            return true;
        };

        let now = stilra_sys::time::monotonic_ns();
        if color.retry_at.is_some_and(|at| now < at) {
            return false;
        }

        color.retry_at = None;
        if !color.published {
            color.published = true;
            sdr_hardware::set_caps(state, Some(color.caps));
        }

        let Some(mut pending) = sdr_hardware::take_pending(state) else {
            return true;
        };

        let prev_active = color
            .staged
            .as_ref()
            .map_or(color.active, |(active, _)| *active);
        let bypass_required = prev_active || color.active;
        if self.modeset && pending.test {
            sdr_hardware::defer(state, pending);

            if !bypass_required {
                return true;
            }

            pending = Pending {
                tables: None,
                test: false,
            };
        }

        let staged = apply_for_frame(state, pending, bypass_required, |pending| {
            color.apply(pending, [&mut self.flip, &mut self.initial])
        });
        match staged {
            Ok(pending) => {
                if let Some(pending) = pending {
                    color.staged = Some((prev_active, pending));
                }
                true
            }
            Err(reason) => {
                stilra_log::warn!("kms", output = self.output, "defer CRTC color: {reason}");
                let at = now.saturating_add(state.drawn_output().refresh_period_ns());
                color.retry_at = Some(at);
                self.pace.due = false;
                match self.pace.timer.set_at(at) {
                    Ok(()) => self.pace.deadline = Some(at),
                    Err(error) => stilra_log::warn!("kms", "arm CRTC color retry: {error}"),
                }
                false
            }
        }
    }

    /// Finalizes or rolls back a staged CRTC LUT update after an atomic commit.
    pub fn commit_crtc_color(&mut self, state: &mut State, ok: bool) {
        if let Some(color) = &mut self.crtc_color {
            color.committed(state, ok);
        }
    }
}

/// Stages the bypass with the same frame that starts using software tuning.
fn apply_for_frame(
    state: &mut State,
    pending: Pending,
    bypass_required: bool,
    mut set: impl FnMut(&Pending) -> Result<(), StageError>,
) -> Result<Option<Pending>, String> {
    match set(&pending) {
        Ok(()) => {
            sdr_hardware::applied(state, &pending, Ok(()));
            Ok(Some(pending))
        }
        Err(StageError::Retry(reason)) => {
            sdr_hardware::defer(state, pending);
            Err(reason)
        }
        Err(StageError::Refused(reason)) if !bypass_required => {
            sdr_hardware::applied(state, &pending, Err(reason));
            Ok(None)
        }
        Err(StageError::Refused(reason)) => {
            let bypass = Pending {
                tables: None,
                test: false,
            };
            if let Err(error) = set(&bypass) {
                sdr_hardware::defer(state, pending);
                return Err(error.reason());
            }

            // Only publish software tuning once requests contain the bypass.
            sdr_hardware::applied(state, &pending, Err(reason));
            sdr_hardware::take_pending(state);
            sdr_hardware::applied(state, &bypass, Ok(()));
            Ok(Some(bypass))
        }
    }
}

impl CrtcColor {
    pub fn committed(&mut self, state: &mut State, ok: bool) {
        if let Some((prev_active, pending)) = self.staged.take()
            && !ok
        {
            self.active = prev_active;
            sdr_hardware::rollback(state, prev_active, pending);
        }
    }
}

#[cfg(test)]
mod tests;
