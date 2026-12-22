//! Popup placement, grab containment, cycle detection, and dismissal.
use crate::handlers::*;
use wm_core::layout::Rect;

impl State {
    pub fn popup_rect(&self, id: u32) -> Option<(Rect, Rect)> {
        let popup = self
            .surfaces
            .iter()
            .find(|s| s.id == id)?
            .popups
            .xdg
            .as_ref()?;

        if popup.dismissed {
            return None;
        }

        let parent = self
            .surfaces
            .iter()
            .find(|s| s.obj == popup.parent && s.rect.is_some())?;

        let content = parent.content();

        Some((content, popup.placed(content, parent.scale, self.bounds())?))
    }

    /// Whether making `parent` the popup parent of `surface` would create a
    /// self-parenting or ancestor cycle.
    pub(super) fn popup_parent_creates_cycle(
        &self,
        surface: &wl_surface::WlSurface,
        parent: &wl_surface::WlSurface,
    ) -> bool {
        if surface == parent {
            return true;
        }

        let mut current = parent.clone();
        for _ in 0..self.surfaces.len() {
            let Some(next) = self
                .surfaces
                .iter()
                .find(|s| s.obj == current)
                .and_then(|s| s.popups.xdg.as_ref())
                .map(|p| p.parent.clone())
            else {
                return false;
            };

            if next == *surface {
                return true;
            }

            current = next;
        }

        true
    }

    pub fn position_popups(&mut self) {
        if self.surfaces.iter().all(|s| s.popups.xdg.is_none()) {
            return;
        }

        self.invalidate_hit_cache();

        let locked = self.session.lock.locked();

        for _ in 0..self.surfaces.len() {
            let mut changed = false;

            for i in 0..self.surfaces.len() {
                let Some(s) = self.surfaces.get(i) else {
                    continue;
                };

                if s.popups.xdg.is_none() {
                    continue;
                }

                let border = s.decoration.corners.rounded();
                let placed = (!locked).then(|| self.popup_rect(s.id)).flatten();

                // A popup whose initial commit arrived while locked (parent had no rect)
                // receives its first configure once unlocked and its parent is placed.
                if !s.mapped
                    && s.configures.sent.is_none()
                    && s.popups.xdg.as_ref().is_some_and(|p| p.pending_configure)
                    && let Some((parent, r)) = placed
                {
                    let (local_x, local_y, w, h) = s.scale.rect_to_logical((
                        r.x.saturating_sub(parent.x),
                        r.y.saturating_sub(parent.y),
                        r.w,
                        r.h,
                    ));
                    self.serial = self.serial.wrapping_add(1);
                    let serial = self.serial;
                    let surf = &mut self.surfaces[i];

                    if let (Some(p), Some(x)) = (&mut surf.popups.xdg, &surf.xdg) {
                        p.role.configure(local_x, local_y, w, h);
                        x.configure(serial);
                        p.pending_configure = false;
                        surf.configures.sent = Some((r.w, r.h, false, false));
                    }
                }

                let s = &self.surfaces[i];
                let rect = placed.filter(|_| s.mapped).map(|(_, placed)| {
                    if border {
                        let size = s.geometry_rect();
                        Rect::new(placed.x, placed.y, size.w, size.h).inset_by(-s.border_width())
                    } else {
                        placed
                    }
                });

                if s.rect != rect || s.decoration.border != border {
                    if let Some(old) = s.rect {
                        self.dirty.add(old)
                    }

                    if let Some(new) = rect {
                        self.dirty.add(new)
                    }

                    self.surfaces[i].rect = rect;
                    self.surfaces[i].decoration.border = border;
                    changed = true;
                }
            }

            if !changed {
                break;
            }
        }
    }

    /// Ends every active popup grab (`popup_done`) without rearranging.
    pub(crate) fn release_popup_grabs(&mut self) {
        for popup in self
            .surfaces
            .iter_mut()
            .filter_map(|s| s.popups.xdg.as_mut())
            .filter(|p| p.grabbed && !p.dismissed)
        {
            popup.dismissed = true;
            popup.role.popup_done();
        }
    }

    /// Whether `surface` is a popup nested under the focused grabbing popup.
    /// A client may map a submenu without its own grab; pressing it stays
    /// inside the grab instead of dismissing the menu chain.
    pub(crate) fn inside_popup_grab(&self, surface: Option<&wl_surface::WlSurface>) -> bool {
        let Some(focused) = self.focused.as_ref().filter(|focused| {
            // perf-ok: one scan per pointer press.
            self.surfaces.iter().any(|s| {
                s.obj == **focused
                    && s.popups
                        .xdg
                        .as_ref()
                        .is_some_and(|p| p.grabbed && !p.dismissed)
            })
        }) else {
            return false;
        };
        let mut current = surface.cloned();

        for _ in 0..self.surfaces.len() {
            let Some(child) = current else {
                return false;
            };
            // perf-ok: popup chain of one surface, a few hops deep.
            let Some(popup) = self
                .surfaces
                .iter()
                .find(|s| s.obj == child)
                .and_then(|s| s.popups.xdg.as_ref())
            else {
                return false;
            };

            if popup.parent == *focused {
                return true;
            }

            current = Some(popup.parent.clone());
        }

        false
    }

    /// Escape closes the innermost popup first: a submenu mapped without its
    /// own grab under the grabbing popup, otherwise the grabbing popup.
    pub(crate) fn dismiss_innermost_popup(&mut self) -> bool {
        let nested = self
            .surfaces
            .iter()
            .rev()
            .filter(|s| s.rect.is_some())
            .filter(|s| {
                s.popups
                    .xdg
                    .as_ref()
                    .is_some_and(|p| !p.grabbed && !p.dismissed)
            })
            .map(|s| s.obj.clone())
            .find(|obj| self.inside_popup_grab(Some(obj)));

        let Some(popup) = nested
            .and_then(|obj| self.surface_mut(&obj))
            .and_then(|s| s.popups.xdg.as_mut())
        else {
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
            .filter_map(|s| s.popups.xdg.as_mut())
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
