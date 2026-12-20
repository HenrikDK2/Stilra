//! Own deferred editor work and make closing terminal for every entry point.

use super::{
    Command,
    capture::Target,
    destination::{Intent, Reply},
};

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Either cancellation or publication claims this job, never both.
#[derive(Clone, Default)]
pub(super) struct Gate(Arc<AtomicBool>);

impl Gate {
    pub fn publish(&self) -> std::io::Result<()> {
        if self.0.swap(true, Ordering::AcqRel) {
            Err(std::io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    }
}

pub(super) enum CaptureAction {
    Now(Target),
    Wait(u64),
}

#[derive(Default)]
pub(super) struct Lifecycle {
    closed: bool,
    command: Option<Command>,
    capture: Option<(u64, Target)>,
    destination: Option<Intent>,
    export: Option<Gate>,
}

impl Lifecycle {
    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn accepts_input(&self) -> bool {
        !self.closed && self.destination.is_none() && !self.waiting() && !self.exporting()
    }

    pub fn waiting(&self) -> bool {
        self.capture.is_some()
    }

    pub fn wait_key(&mut self, key: u32) {
        if (self.waiting() || self.exporting()) && key == 1 {
            self.close();
        }
    }

    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }

    pub fn begin_export(&mut self) -> Option<Gate> {
        if !self.accepts_input() {
            return None;
        }
        let gate = Gate::default();
        self.export = Some(gate.clone());
        Some(gate)
    }

    pub fn finish_export(&mut self) -> bool {
        self.export.take().is_some() && !self.closed
    }

    pub fn close(&mut self) {
        if self
            .export
            .as_ref()
            .is_some_and(|gate| gate.0.swap(true, Ordering::AcqRel))
        {
            return;
        }
        self.closed = true;
        self.command = None;
        self.capture = None;
        self.destination = None;
    }

    pub fn queue(&mut self, command: Command) {
        if self.accepts_input() {
            self.command = Some(command);
        }
    }

    pub fn take_command(&mut self) -> Option<Command> {
        if self.closed {
            return None;
        }

        self.command.take()
    }

    pub fn request_capture(&mut self, target: Target, at: Option<u64>) -> Option<CaptureAction> {
        if !self.accepts_input() {
            return None;
        }

        match at {
            Some(deadline) => {
                self.capture = Some((deadline, target));
                Some(CaptureAction::Wait(deadline))
            }
            None => Some(CaptureAction::Now(target)),
        }
    }

    pub fn capture_due(&mut self, now: u64) -> Option<CaptureAction> {
        if self.closed {
            return None;
        }

        let deadline = self.capture.as_ref()?.0;

        if now < deadline {
            return Some(CaptureAction::Wait(deadline));
        }

        let (_, target) = self.capture.take()?;
        Some(CaptureAction::Now(target))
    }

    pub fn destination_pending(&self) -> bool {
        self.destination.is_some()
    }

    pub fn start_destination(&mut self, intent: Intent) -> bool {
        if !self.accepts_input() {
            return false;
        }

        self.destination = Some(intent);
        true
    }

    pub fn destination_failed(&mut self) {
        self.destination = None;
    }

    pub fn destination_reply(&mut self, reply: Reply) -> Option<(Intent, Reply)> {
        if self.closed {
            return None;
        }

        Some((self.destination.take()?, reply))
    }
}

impl Drop for Lifecycle {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
