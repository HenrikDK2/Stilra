use stilra_wlclient::{OutputId, monotonic_ns};

use super::{
    Editor, Mode, Result,
    lifecycle::CaptureAction,
    selection::Selection,
    toolbar::{OptionsMenu, Stage},
    topology::Window,
};

pub(super) enum Target {
    Region(OutputId),
    Screen(OutputId),
    Window(OutputId, Window),
}

impl Editor {
    fn target_window(&self) -> Option<(OutputId, &Window)> {
        let (id, point) = self.target?;
        let name = self.displays.output(id)?.name();

        self.topology.window(name, point).map(|window| (id, window))
    }

    fn capture_target(&self) -> Option<Target> {
        match self.mode {
            Mode::Region => self
                .selection
                .as_ref()
                .filter(|selection| selection.confirmed)
                .map(|selection| Target::Region(selection.output)),
            Mode::Output => self
                .pointer
                .or(self.target)
                .map(|(id, _)| Target::Screen(id)),
            Mode::Window => self
                .target_window()
                .map(|(id, window)| Target::Window(id, window.clone())),
        }
    }

    pub(super) fn start_capture(&mut self) {
        if !self.lifecycle.accepts_input() {
            return;
        }

        let Some(target) = self.capture_target() else {
            return;
        };

        self.controls.options = OptionsMenu::Closed;
        self.focus = None;
        let delay =
            u64::from(self.controls.delay) * 1_000_000_000 / u64::from(stilra_os::time::scale());

        let at = (delay != 0 || self.controls.pointer).then(|| monotonic_ns() + delay);

        match self.lifecycle.request_capture(target, at) {
            Some(CaptureAction::Wait(_)) => self.displays.hide(),
            Some(CaptureAction::Now(target)) => self.finish_capture(target, false),
            None => {}
        }
    }

    pub(super) fn capture_due(&mut self) -> Option<u64> {
        match self.lifecycle.capture_due(monotonic_ns()) {
            Some(CaptureAction::Wait(deadline)) => Some(deadline),
            Some(CaptureAction::Now(target)) => {
                self.finish_capture(target, true);
                None
            }
            None => None,
        }
    }

    fn finish_capture(&mut self, target: Target, refresh: bool) {
        if self.lifecycle.closed() {
            return;
        }

        self.capture.include_pointer(self.controls.pointer);

        match self.capture_selection(target, refresh) {
            Ok(()) => {
                self.controls.stage = Stage::Annotation;
            }
            Err(error) => self.action_failed("capture", None, error.as_ref()),
        }

        self.change();
    }

    fn capture_selection(&mut self, target: Target, refresh: bool) -> Result<()> {
        let id = match &target {
            Target::Region(id) | Target::Screen(id) | Target::Window(id, _) => *id,
        };

        let bounds = self.bounds(id).ok_or("capture output disappeared")?;

        if refresh {
            let name = self
                .displays
                .output(id)
                .ok_or("capture output disappeared")?
                .name()
                .to_owned();
            let still = self.capture.output(&name)?;
            self.frames.insert(name, still);
        }

        let mut selection = Selection::new(id, bounds);

        match target {
            Target::Region(_) => return Ok(()),
            Target::Screen(_) => selection.crop.set(bounds),
            Target::Window(_, window) => {
                selection.crop.set(window.area);
                let still = self.capture.window(&window.id)?;
                selection.window = Some((window.area, window.border.surround(still)));
            }
        }

        selection.confirmed = true;
        self.selection = Some(selection);

        Ok(())
    }
}
