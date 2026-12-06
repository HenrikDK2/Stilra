use super::*;

impl Window {
    pub(super) fn update_states(
        &mut self,
        atoms: &Atoms,
        iconic: bool,
        fullscreen: bool,
        maximized: Option<bool>,
    ) -> bool {
        let changed = self.iconic != Some(iconic)
            || self.fullscreen != fullscreen
            || self.maximized != maximized;

        if !changed {
            return false;
        }

        self.iconic = Some(iconic);
        self.fullscreen = fullscreen;
        self.maximized = maximized;
        self.states.retain(|atom| {
            *atom != atoms.hidden
                && *atom != atoms.fullscreen
                && (maximized.is_none() || (*atom != atoms.max_horz && *atom != atoms.max_vert))
        });

        if iconic {
            self.states.push(atoms.hidden);
        }

        if fullscreen {
            self.states.push(atoms.fullscreen);
        }

        if maximized == Some(true) {
            self.states.extend([atoms.max_horz, atoms.max_vert]);
        }

        true
    }
}

pub(super) fn configure_managed(
    conn: &mut Connection,
    id: u32,
    window: &mut Window,
    surface: &crate::state::Surface,
    scale: crate::scale::Scale,
) -> io::Result<()> {
    if window.override_redirect || surface.rect.is_none() {
        return Ok(());
    }

    let content = surface.content();
    let (left, top, width, height) =
        scale.rect_to_logical((content.x, content.y, content.w, content.h));
    let [shadow_left, shadow_right, shadow_top, shadow_bottom] =
        window.extents().unwrap_or_default();
    let rect = Rect::new(
        left - shadow_left,
        top - shadow_top,
        (width + shadow_left + shadow_right).max(1),
        (height + shadow_top + shadow_bottom).max(1),
    );

    // Keep the cache in X units for synthetic ConfigureNotify and scale reloads.
    if window.rect != Some(rect) {
        conn.configure_window(
            id,
            31,
            &[
                rect.x as u32,
                rect.y as u32,
                rect.w as u32,
                rect.h as u32,
                0,
            ],
        )?;
        window.rect = Some(rect);
    }

    Ok(())
}

/// Applies X11 client messages that change a managed window's visibility.
pub(super) fn handle_visibility_request(
    state: &mut State,
    atoms: &Atoms,
    window: u32,
    kind: u32,
    event: Event,
) -> bool {
    if kind != atoms.state && kind != atoms.change_state && kind != atoms.active {
        return false;
    }

    let Some(surface) = state
        .surfaces
        .iter()
        .find(|surface| surface.xwindow == Some(window) && surface.mapped && !surface.xoverride)
    else {
        return false;
    };
    let id = surface.id;

    if atoms.iconic_request(event) {
        state.set_minimized(id, true);
        return true;
    }

    let minimized = state.minimized(surface);

    if let Some((_, minimized)) = atoms.state_request(event, atoms.hidden, minimized) {
        state.set_minimized(id, minimized);
    }

    if kind == atoms.active {
        state.activate_toplevel(id);
        return true;
    }

    false
}
