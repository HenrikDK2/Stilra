//! Popup placement, grab containment, nesting limits, and dismissal.
use crate::handlers::*;
use crate::state::{MAX_NESTING_DEPTH, NestingError, Surface, SurfaceIndex, check_nesting};
use wm_core::layout::Rect;

impl State {
    /// The content area of popup `id`'s parent and where the popup sits on it, both on screen.
    pub fn popup_rect(&self, id: u32) -> Option<(Rect, Rect)> {
        let popup = self.surfaces.iter().find(|s| s.id == id)?;
        let parent = &popup.popup.as_ref()?.parent;
        let parent = self.surfaces.iter().find(|s| s.obj == *parent)?;

        self.popup_rect_on(popup, parent)
    }

    /// `popup_rect` of a popup whose parent is not on screen: as if it filled the output's corner.
    pub(super) fn hidden_popup_rect(
        &self,
        surface: &wl_surface::WlSurface,
    ) -> Option<(Rect, Rect)> {
        let popup = self.surfaces.iter().find(|s| s.obj == *surface)?;
        let role = popup.popup.as_ref()?;
        let parent = self.surfaces.iter().find(|s| s.obj == role.parent)?;
        let size = parent.geometry_rect();
        let content = Rect::new(0, 0, size.w, size.h);

        Some((content, role.placed(content, parent.scale, self.bounds())?))
    }

    fn popup_rect_on(&self, popup: &Surface, parent: &Surface) -> Option<(Rect, Rect)> {
        parent.rect?;
        let content = parent.content();
        let placed = popup
            .popup
            .as_ref()?
            .placed(content, parent.scale, self.bounds())?;

        Some((content, placed))
    }

    /// Whether `parent` may become the popup parent of `surface`.
    pub(super) fn check_popup_parent(
        &self,
        surface: &wl_surface::WlSurface,
        parent: &wl_surface::WlSurface,
    ) -> Result<(), NestingError> {
        check_nesting(
            &self.surfaces,
            surface,
            parent,
            |s| &s.obj,
            |s| s.popup.as_ref().map(|popup| &popup.parent),
        )
    }

    pub fn position_popups(&mut self) {
        if self.surfaces.iter().all(|s| s.popup.is_none()) {
            return;
        }

        self.invalidate_hit_cache();

        let locked = self.session_lock.locked();
        let mut parents = std::mem::take(&mut self.arrange_scratch.parents);
        let mut popups = std::mem::take(&mut self.arrange_scratch.popups);
        parents.rebuild(&self.surfaces);
        parents.popups_after_parents(&self.surfaces, &mut popups);

        for &index in &popups {
            let popup = &self.surfaces[index];
            let placed = parents
                .parent(popup)
                .filter(|_| !locked)
                .and_then(|parent| self.popup_rect_on(popup, &self.surfaces[parent]));

            if let Some((parent, rect)) = placed {
                self.configure_waiting_popup(index, parent, rect);
            }

            self.place_popup(index, placed.map(|(_, rect)| rect));
        }

        self.arrange_scratch.parents = parents;
        self.arrange_scratch.popups = popups;
    }

    /// A popup whose initial commit arrived while locked (parent had no rect)
    /// receives its first configure once unlocked and its parent is placed.
    fn configure_waiting_popup(&mut self, index: usize, parent: Rect, rect: Rect) {
        let surface = &mut self.surfaces[index];

        if surface.mapped || surface.configured.is_some() {
            return;
        }

        let Some(popup) = surface.popup.as_mut().filter(|p| p.pending_configure) else {
            return;
        };

        let (local_x, local_y, w, h) = surface.scale.rect_to_logical((
            rect.x.saturating_sub(parent.x),
            rect.y.saturating_sub(parent.y),
            rect.w,
            rect.h,
        ));
        self.serial = self.serial.wrapping_add(1);

        if let Some(xdg) = &surface.xdg {
            popup.role.configure(local_x, local_y, w, h);
            xdg.configure(self.serial);
            popup.pending_configure = false;
            surface.configured = Some((rect.w, rect.h, false, false));
        }
    }

    /// Moves popup `index` to `placed`, its content area; `None` takes it off the screen.
    fn place_popup(&mut self, index: usize, placed: Option<Rect>) {
        let surface = &mut self.surfaces[index];
        let border = surface.outline_corners.rounded();
        let rect = placed.filter(|_| surface.mapped).map(|placed| {
            if border {
                let size = surface.geometry_rect();
                Rect::new(placed.x, placed.y, size.w, size.h).inset_by(-surface.border_width())
            } else {
                placed
            }
        });

        if surface.rect == rect && surface.border == border {
            return;
        }

        for area in [surface.rect, rect].into_iter().flatten() {
            self.dirty.add(area);
        }

        surface.rect = rect;
        surface.border = border;
    }

    /// Ends every active popup grab (`popup_done`) without rearranging.
    pub(crate) fn release_popup_grabs(&mut self) {
        for popup in self
            .surfaces
            .iter_mut()
            .filter_map(|s| s.popup.as_mut())
            .filter(|p| p.grabbed && !p.dismissed)
        {
            popup.dismissed = true;
            popup.role.popup_done();
        }
    }

    /// The popup holding both the keyboard focus and an active grab.
    fn focused_grab(&self) -> Option<&wl_surface::WlSurface> {
        self.focused.as_ref().filter(|focused| {
            // perf-ok: one scan per pointer press.
            self.surfaces.iter().any(|s| {
                s.obj == **focused && s.popup.as_ref().is_some_and(|p| p.grabbed && !p.dismissed)
            })
        })
    }

    /// Whether `surface` is a popup nested under the focused grabbing popup.
    /// A client may map a submenu without its own grab; pressing it stays
    /// inside the grab instead of dismissing the menu chain.
    pub(crate) fn inside_popup_grab(&self, surface: Option<&wl_surface::WlSurface>) -> bool {
        let (Some(grab), Some(surface)) = (self.focused_grab(), surface) else {
            return false;
        };
        let parents = SurfaceIndex::build(&self.surfaces);

        parents
            .position(surface)
            .is_some_and(|index| self.popup_nested_in(&parents, index, grab))
    }

    /// Whether the popups surface `index` hangs from lead to `ancestor`.
    fn popup_nested_in(
        &self,
        parents: &SurfaceIndex,
        index: usize,
        ancestor: &wl_surface::WlSurface,
    ) -> bool {
        let mut current = index;

        for _ in 0..MAX_NESTING_DEPTH {
            let surface = &self.surfaces[current];

            if surface
                .popup
                .as_ref()
                .is_some_and(|popup| popup.parent == *ancestor)
            {
                return true;
            }

            let Some(parent) = parents.parent(surface).filter(|_| surface.popup.is_some()) else {
                return false;
            };
            current = parent;
        }

        false
    }

    /// Escape closes the innermost popup first: a submenu mapped without its
    /// own grab under the grabbing popup, otherwise the grabbing popup.
    pub(crate) fn dismiss_innermost_popup(&mut self) -> bool {
        let nested = self.focused_grab().and_then(|grab| {
            let parents = SurfaceIndex::build(&self.surfaces);

            (0..self.surfaces.len()).rev().find(|&index| {
                let surface = &self.surfaces[index];

                surface.rect.is_some()
                    && surface
                        .popup
                        .as_ref()
                        .is_some_and(|p| !p.grabbed && !p.dismissed)
                    && self.popup_nested_in(&parents, index, grab)
            })
        });

        let Some(popup) = nested.and_then(|index| self.surfaces[index].popup.as_mut()) else {
            return self.dismiss_popup();
        };

        popup.dismissed = true;
        popup.role.popup_done();
        self.arrange();

        true
    }

    pub fn dismiss_popup(&mut self) -> bool {
        if let Some(p) = self
            .surfaces
            .iter_mut()
            .rev()
            .filter(|s| s.rect.is_some())
            .filter_map(|s| s.popup.as_mut())
            .find(|p| p.grabbed && !p.dismissed)
        {
            p.dismissed = true;
            p.role.popup_done();
            self.arrange();
            true
        } else {
            false
        }
    }
}
