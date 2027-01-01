use crate::commit::apply::attach::ApplyAttachStateOps as _;
use crate::commit::apply::steps::ApplyStepsStateOps as _;
use crate::commit::dmabuf::yuv::DmabufYuvStateOps as _;
use crate::commit::lazy_leave::LazyLeaveStateOps as _;
use crate::commit::scaled::ScaledStateOps as _;
use crate::render::direct::DirectState;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::access::AccessState as _;
use crate::state::place::PlaceState as _;
use crate::window_management::surface_scale::SurfaceScaleState as _;
pub(crate) mod finish;
use super::*;

pub(crate) mod attach;
pub(crate) mod steps;

/// `State` operations of this module.
pub(crate) trait ApplyStateOps {
    /// Applies a commit with the planes and colours of the monitor that shows the surface.
    fn apply_commit(&mut self, index: usize);
}

impl ApplyStateOps for State {
    #[inline]
    fn apply_commit(&mut self, index: usize) {
        self.in_view_of(index, |state| state.apply_commit_here(index));
    }
}

trait ApplyStateLocal {
    fn apply_commit_here(&mut self, index: usize);
}

impl ApplyStateLocal for State {
    fn apply_commit_here(&mut self, index: usize) {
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
            .and_then(crate::render::direct::DirectPresent::from_resource);
        self.leave_lazy_for_other_buffer(index, lease.is_some());

        if !self.begin_scaled_import(index) {
            return;
        }

        // A placed buffer cannot use the unscaled plane or write-through paths.
        let resample = self.surfaces[index].scaling.resample;
        let retain = !resample && self.retain_candidate(index);
        self.prepare_import(index, retain);
        crate::render::hdr_surface::begin(&mut self.surfaces[index]);

        // P010 reconversion writes native words after the SDR mirror is swapped out.
        if staged.reconvert {
            self.reconvert_yuv(index);
        }

        let mut pass = self.apply_pending(index);
        self.first_configure(index, popup_rect, bounds);

        let preserve_read_white =
            self.surfaces[index].staged.buffer.is_preserved() && !staged.reconvert;
        if !self.attach_buffer(index, &mut pass, (lease.as_ref(), retain), bounds) {
            return;
        }

        self.settle_import(
            index,
            staged.color_changed,
            preserve_read_white,
            lease.as_ref(),
        );
        self.apply_hints(index, &staged, pass);
    }
}
