//! One commit, in the order its parts must run.

mod attach;
mod finish;
mod steps;

use crate::CommitHooks;
use steps::ApplyStepsStateOps as _;
use wm_capture_ops::surface_scale::SurfaceScaleState as _;
use wm_commit_pixels::dmabuf::yuv::DmabufYuvStateOps as _;
use wm_commit_pixels::lazy_leave::LazyLeaveStateOps as _;
use wm_commit_pixels::scaled::ScaledStateOps as _;
use wm_focus::place::PlaceState as _;
use wm_gpu_frame::direct::DirectState as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;

pub use attach::ApplyAttachStateOps;
pub use steps::Pass;

/// Applies a commit with the planes and colours of the monitor that shows the surface.
#[inline]
pub fn apply_commit<H: CommitHooks>(state: &mut State, index: usize) {
    state.in_view_of(index, |state| state.apply_commit_here::<H>(index));
}

trait ApplyStateLocal {
    fn apply_commit_here<H: CommitHooks>(&mut self, index: usize);
}

impl ApplyStateLocal for State {
    fn apply_commit_here<H: CommitHooks>(&mut self, index: usize) {
        self.callbacks.occlusion.commits = self.callbacks.occlusion.commits.wrapping_add(1);

        self.sync_surface_scale(index);

        let bounds = self.bounds();
        let s = &self.surfaces[index];
        let popup_rect = s.popups.xdg.as_ref().and_then(|_| self.popup_rect(s.id));
        let staged = self.apply_staged(index);

        let s = &self.surfaces[index];
        let lease = s
            .staged
            .buffer
            .as_set()
            .and_then(wm_commit_model::direct::DirectPresent::from_resource);
        self.leave_lazy_for_other_buffer(index, lease.is_some());

        if !self.begin_scaled_import(index) {
            return;
        }

        // A placed buffer cannot use the unscaled plane or write-through paths.
        let resample = self.surfaces[index].scaling.resample;
        let retain = !resample && self.retain_candidate(index);
        self.prepare_import(index, retain);
        wm_commit_pixels::hdr_import::begin(&mut self.surfaces[index]);

        // P010 reconversion writes native words after the SDR mirror is swapped out.
        if staged.reconvert {
            self.reconvert_yuv(index);
        }

        let mut pass = self.apply_pending(index);
        self.first_configure(index, popup_rect, bounds);

        let preserve_read_white =
            self.surfaces[index].staged.buffer.is_preserved() && !staged.reconvert;
        if !self.attach_buffer::<H>(index, &mut pass, (lease.as_ref(), retain), bounds) {
            return;
        }

        self.settle_import(
            index,
            staged.color_changed,
            preserve_read_white,
            lease.as_ref(),
        );
        self.apply_hints::<H>(index, &staged, pass);
    }
}
