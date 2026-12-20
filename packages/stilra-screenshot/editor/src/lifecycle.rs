//! Own deferred editor work and make closing terminal for every entry point.

use super::{
    Command,
    capture::Target,
    destination::{Intent, Reply},
};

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
}

impl Lifecycle {
    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn accepts_input(&self) -> bool {
        !self.closed && self.destination.is_none() && !self.waiting()
    }

    pub fn waiting(&self) -> bool {
        self.capture.is_some()
    }

    pub fn wait_key(&mut self, key: u32) {
        if self.waiting() && key == 1 {
            self.close();
        }
    }

    pub fn close(&mut self) {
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

#[cfg(test)]
mod tests;
