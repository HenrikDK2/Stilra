use wm_capture_ops::window::intake::WindowIntake as _;
use wm_commit::pad::PadState as _;
use wm_commit_dmabuf::renderer_damage::GpuDamageRenderer;
use wm_render::commit_damage::DamageStateOps as _;
use wm_render::presentation::PresentationSurface as _;
use wm_state::State;
use wm_xwayland::XSurface;

/// An X11 dialog can need launch feedback even when the desktop model
/// does not place it. Override-redirect windows bypass that feedback.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct FirstMap {
    pub(super) place: bool,
    pub(super) announce: bool,
}

impl FirstMap {
    pub(super) fn resolve(toplevel: bool, x: &XSurface) -> Self {
        Self {
            place: toplevel || (x.window.is_some() && !x.floating),
            announce: toplevel || (x.window.is_some() && !x.override_redirect),
        }
    }
}

/// `State` operations of this module.
pub(crate) trait ApplyFinishStateOps {
    /// Called only after a successful import and geometry update. Capture
    /// and the GPU both need the original damage before it can be cleared.
    fn finish_commit_damage(&mut self, index: usize);
}

impl ApplyFinishStateOps for State {
    fn finish_commit_damage(&mut self, index: usize) {
        self.damage_committed_surface(index);

        self.damage_padding(index);
        self.capture_commit(index);
        let s = &mut self.surfaces[index];
        s.commit_feedback(&mut self.trace);

        if let Some(gpu) = &mut self.render.gpu {
            gpu.damage(s);
        }

        wm_ops_base::profile::storage::backing(s, wm_ops_base::profile::storage::Change::Commit);
        s.frames.committed = s.frames.callbacks.len();
        s.damage.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_map_distinguishes_placement_from_launch_feedback() {
        for (window, floating, override_redirect, place, announce) in [
            (None, false, false, false, false),
            (Some(1), false, false, true, true),
            (Some(1), true, false, false, true),
            (Some(1), false, true, true, false),
            (Some(1), true, true, false, false),
        ] {
            let x = XSurface {
                window,
                floating,
                override_redirect,
                ..Default::default()
            };
            assert_eq!(FirstMap::resolve(false, &x), FirstMap { place, announce });
            assert_eq!(
                FirstMap::resolve(true, &x),
                FirstMap {
                    place: true,
                    announce: true
                }
            );
        }
    }
}
