use std::{ffi::OsString, io, os::unix::net::UnixStream, path::PathBuf, sync::Arc};

use stilra_desktop::{executable, is_executable};
use stilra_sys::inherit::descriptor;
use wayland_server::DisplayHandle;

use crate::{capture::policy::Origin, state::State};

use super::Programs;

pub(super) struct Screenshot {
    binary: Option<PathBuf>,
    request: Option<bool>,
    active: Option<Arc<Origin>>,
}

impl Screenshot {
    pub(super) fn new() -> Self {
        let binary = std::env::current_exe()
            .ok()
            .map(|path| path.with_file_name("screenshot"))
            .filter(|path| is_executable(path))
            .or_else(|| executable("screenshot"));
        Self {
            binary,
            request: None,
            active: None,
        }
    }
}

impl Programs {
    pub fn request_screenshot(&mut self, full: bool) {
        if self.screenshot.binary.is_some() {
            self.screenshot.request = Some(full);
        }
    }
}

impl State {
    pub(crate) fn start_screenshot(&mut self, display: &DisplayHandle) {
        let Some(full) = self.programs.screenshot.request.take() else {
            return;
        };

        if self.session_lock.locked()
            || self.outputs.is_empty()
            || self
                .programs
                .screenshot
                .active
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
        let programs = &self.programs;
        let binary = programs
            .screenshot
            .binary
            .as_ref()
            .expect("resolved screenshot");
        let args = self.screenshot_targets(full);
        let mut launch = programs.session_command(binary.as_os_str(), args, &programs.socket);
        let (server, client) = UnixStream::pair()?;
        let fd = descriptor(launch.command_mut(), client)?;
        launch.command_mut().env("WAYLAND_SOCKET", fd.to_string());
        self.programs.children.spawn(&mut launch)?;
        let origin = Arc::new(Origin::screenshot(&server, &self.policy));
        display.clone().insert_client(server, origin.clone())?;
        self.programs.screenshot.active = Some(origin);

        Ok(())
    }

    fn screenshot_targets(&self, full: bool) -> Vec<OsString> {
        let (x, y) = self.hover.position;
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
        windows.sort_by_key(|(surface, _)| {
            (
                surface.stack,
                self.model
                    .stack()
                    .position(|id| Some(id) == surface.stack_root),
            )
        });

        for (window, rect) in windows.into_iter().rev() {
            let border = if window.border {
                window.border_width()
            } else {
                0
            };
            let color = u32::from_be_bytes(window.border_color);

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
