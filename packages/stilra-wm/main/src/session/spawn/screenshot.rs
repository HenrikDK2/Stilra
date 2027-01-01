//! Screenshot tool launch: which output and windows it is offered, and the
//! capture origin of its private connection. `wm_session` starts the process.

use crate::input::pointer::follow::PointerFollowSurface as _;
use std::{ffi::OsString, io, os::unix::net::UnixStream, sync::Arc};

use wayland_server::DisplayHandle;

use crate::{capture::policy::Origin, state::State};

/// Spawn screenshot behaviour of the compositor.
pub(crate) trait SpawnScreenshotState {
    fn start_screenshot(&mut self, display: &DisplayHandle);
    fn launch_screenshot(&mut self, display: &DisplayHandle, full: bool) -> io::Result<()>;
    fn screenshot_targets(&self, full: bool) -> Vec<OsString>;
}

impl SpawnScreenshotState for State {
    fn start_screenshot(&mut self, display: &DisplayHandle) {
        let Some(full) = self.session.programs.take_screenshot_request() else {
            return;
        };

        if self.session.lock.locked()
            || self.outputs.is_empty()
            || self
                .capture
                .screenshot
                .as_ref()
                .is_some_and(|origin| !origin.is_gone())
        {
            return;
        }

        if let Err(error) = self.launch_screenshot(display, full)
            && error.kind() != io::ErrorKind::NotFound
        {
            stilra_log::warn!("app", "screenshot: {error}");
        }
    }

    fn launch_screenshot(&mut self, display: &DisplayHandle, full: bool) -> io::Result<()> {
        let args = self.screenshot_targets(full);
        let (server, client) = UnixStream::pair()?;
        self.session.programs.spawn_screenshot(args, client)?;
        let origin = Arc::new(Origin::screenshot(&server, &self.consent.policy));
        display.clone().insert_client(server, origin.clone())?;
        self.capture.screenshot = Some(origin);

        Ok(())
    }

    fn screenshot_targets(&self, full: bool) -> Vec<OsString> {
        let (x, y) = self.pointer.hover.position;
        let point = wm_core::layout::Rect::new(x.floor() as i32, y.floor() as i32, 1, 1);
        let output = self
            .outputs
            .iter()
            .find(|output| !point.clip(output.canvas).is_empty())
            .unwrap_or(&self.outputs[self.model.focused_monitor()]);
        let mut args = vec!["--output".into(), output.name.clone().into()];

        if full {
            args.push("--full".into());
            return args;
        }

        let mut windows: Vec<_> = self
            .surfaces
            .iter()
            .filter(|surface| surface.mapped && surface.focusable_window() == Some(surface.id))
            .filter_map(|surface| surface.rect.map(|rect| (surface, rect)))
            .collect();
        // Stack position of each window, the first one winning as `position` would.
        let mut stack = std::collections::HashMap::new();

        for (position, id) in self.model.stack().enumerate() {
            stack.entry(id).or_insert(position);
        }

        // perf-ok: stable sort keeps surface order among windows with the same stack keys.
        windows.sort_by_key(|(surface, _)| {
            let position = surface
                .order
                .root
                .and_then(|root| stack.get(&root).copied());
            (surface.order.layer, position)
        });

        for (window, rect) in windows.into_iter().rev() {
            let border = if window.decoration.border {
                window.border_width()
            } else {
                0
            };
            let color = u32::from_be_bytes(window.decoration.border_color);

            for output in self
                .outputs
                .iter()
                .filter(|output| !rect.clip(output.canvas).is_empty())
            {
                let area = rect.clip(output.canvas);
                let (x, y) = output.to_logical((f64::from(area.x), f64::from(area.y)));
                let (right, bottom) =
                    output.to_logical((f64::from(area.x + area.w), f64::from(area.y + area.h)));
                args.extend([
                    "--window".into(),
                    output.name.clone().into(),
                    format!("{:08x}{:016x}", window.id, window.map_generation).into(),
                    (x.round() as i32 - output.position.0).to_string().into(),
                    (y.round() as i32 - output.position.1).to_string().into(),
                    ((right - x).round() as i32).to_string().into(),
                    ((bottom - y).round() as i32).to_string().into(),
                    border.to_string().into(),
                    color.to_string().into(),
                ]);
            }
        }

        args
    }
}
