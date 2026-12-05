use super::{HELPER, Request, view::Layout};
use std::os::fd::AsFd;
use stilra_app::overlay::Input;
use stilra_polkit_agent::helper::{Event, Helper};
use stilra_sys::{
    event::{Poll, SignalWatch},
    secret::SecretInput,
};

use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Success,
    Failed,
    Cancelled,
}

pub struct Dialog {
    pub request: Request,
    pub user: usize,
    pub details: bool,
    pub prompt: Option<(String, bool)>,
    pub notice: String,
    pub retry: bool,
    pub answer: SecretInput,
    pub dirty: bool,
    pub outcome: Outcome,
    pub focus: usize,
    attempts: usize,
    helper: Option<Helper>,
}

impl Dialog {
    pub fn new(request: Request) -> Self {
        Self {
            request,
            user: 0,
            details: false,
            prompt: None,
            notice: String::new(),
            retry: false,
            answer: SecretInput::new(2048),
            dirty: true,
            outcome: Outcome::Open,
            focus: 2,
            attempts: 0,
            helper: None,
        }
    }

    pub fn finish(&mut self, outcome: Outcome) {
        self.answer.clear();
        self.helper.take();
        self.checked_clear();
        self.outcome = outcome;
    }

    fn checked_clear(&self) {
        #[cfg(debug_assertions)]
        if std::env::var_os("STILRA_TEST_POLKIT_EVENTS").is_some() {
            assert!(self.answer.is_erased());
            println!("cleared");
        }
    }

    pub fn start(&mut self, signals: &SignalWatch, poll: &Poll) {
        self.helper.take();
        self.answer.clear();
        self.prompt = None;
        self.dirty = true;
        let challenge = &self.request.challenge;

        match Helper::start(&challenge.users[self.user], &challenge.cookie, signals) {
            Ok(helper) if poll.watch(helper.as_fd(), HELPER).is_ok() => self.helper = Some(helper),
            _ => self.finish(Outcome::Failed),
        }
    }

    pub fn ready(&mut self, signals: &SignalWatch, poll: &Poll) {
        let Some(helper) = &mut self.helper else {
            return;
        };

        let Ok(events) = helper.read() else {
            self.finish(Outcome::Failed);
            return;
        };

        for event in events {
            self.dirty = true;

            match event {
                Event::Prompt { text, visible } => {
                    self.answer.clear();
                    self.prompt = Some((text, visible));
                    self.focus = 2;

                    #[cfg(debug_assertions)]
                    if std::env::var_os("STILRA_TEST_POLKIT_EVENTS").is_some() {
                        println!("prompt");
                    }
                }
                Event::Error(text) => {
                    self.answer.clear();
                    self.notice = text;
                }
                Event::Notice(text) => self.notice = text,
                Event::Success => {
                    self.finish(Outcome::Success);
                    return;
                }
                Event::Failure => {
                    self.attempts += 1;

                    if self.attempts >= 3 {
                        self.finish(Outcome::Failed);
                    } else {
                        self.retry = true;
                        self.start(signals, poll);
                    }

                    return;
                }
            }
        }
    }

    fn activate(&mut self, control: usize, signals: &SignalWatch, poll: &Poll) {
        match control {
            0 => self.details = !self.details,
            1 if self.request.challenge.users.len() > 1 => {
                self.user = (self.user + 1) % self.request.challenge.users.len();
                self.notice.clear();
                self.start(signals, poll);
            }
            2 | 4 if self.prompt.is_some() => {
                self.prompt = None;

                if self
                    .helper
                    .as_mut()
                    .is_none_or(|h| h.submit(&mut self.answer).is_err())
                {
                    self.finish(Outcome::Failed);
                }

                self.checked_clear();
            }
            3 => self.finish(Outcome::Cancelled),
            _ => {}
        }

        self.dirty = true;
    }

    pub fn input(&mut self, event: Input, layout: &Layout, signals: &SignalWatch, poll: &Poll) {
        match event {
            Input::Key(key) => match key.key {
                1 => self.finish(Outcome::Cancelled),
                15 => {
                    self.focus = (self.focus + if key.mods.shift() { 4 } else { 1 }) % 5;
                    self.dirty = true;
                }
                28 | 96 if !key.repeated => self.activate(self.focus, signals, poll),
                14 if self.focus == 2 => {
                    self.answer.pop();
                    self.dirty = true;
                }
                _ if self.focus == 2 && self.prompt.is_some() => {
                    if let Some(ch) = key.text {
                        self.dirty |= self.answer.push(ch);
                    }
                }
                _ => {}
            },
            Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            }) => {
                if let Some(control) = layout
                    .controls
                    .iter()
                    .position(|rect| rect.contains(x as i32, y as i32))
                {
                    self.focus = control;

                    if control != 2 {
                        self.activate(control, signals, poll);
                    }

                    self.dirty = true;
                }
            }
            _ => {}
        }
    }
}
