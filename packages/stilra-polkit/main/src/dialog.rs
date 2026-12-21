use super::{HELPER, Request, view::Layout};
use std::os::fd::AsFd;
use stilra_app::{
    motion::MotionPreference,
    overlay::Input,
    text_field::{self, Credential},
    ui::{TextEdit, interact::PointerHit, widgets::DisclosureMotion},
};

use stilra_input::keys::{
    KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_SPACE, KEY_TAB, KEY_UP,
};
use stilra_polkit_agent::{
    helper::{Event, Helper},
    identity::default_index,
};
use stilra_sys::event::{Poll, SignalWatch};
use stilra_sys::peercred::effective_uid;

use stilra_wlclient::{BUTTON_LEFT, PointerEvent, monotonic_ns};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Success,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Error,
}

pub struct Dialog {
    pub request: Request,
    pub user: usize,
    pub picker: Option<usize>,
    pub details: DisclosureMotion,
    duration_ns: u64,
    pub prompt: Option<(String, bool)>,
    pub notice: String,
    pub notice_kind: NoticeKind,
    pub retry: bool,
    pub answer: TextEdit<Credential>,
    pub dirty: bool,
    pub outcome: Outcome,
    pub focus: usize,
    attempts: usize,
    helper: Option<Helper>,
}

impl Dialog {
    pub fn new(request: Request) -> Self {
        let user = default_index(&request.challenge.users, effective_uid());

        Self {
            request,
            user,
            picker: None,
            details: DisclosureMotion::default(),
            duration_ns: MotionPreference::session().duration_ns(DisclosureMotion::DURATION_MS),
            prompt: None,
            notice: String::new(),
            notice_kind: NoticeKind::Info,
            retry: false,
            answer: Credential::field(2048),
            dirty: true,
            outcome: Outcome::Open,
            focus: 2,
            attempts: 0,
            helper: None,
        }
    }

    pub fn frame(&mut self, now: u64) -> (bool, Option<u64>) {
        self.dirty |= self.details.advance(now);
        let deadline = self
            .details
            .moving()
            .then(|| now + stilra_app::SCROLL_FRAME_NS);
        (std::mem::take(&mut self.dirty), deadline)
    }

    pub fn finish(&mut self, outcome: Outcome) {
        self.answer.clear();
        self.helper.take();
        self.outcome = outcome;
    }

    pub fn start(&mut self, signals: &SignalWatch, poll: &Poll) {
        self.helper.take();
        self.answer.clear();
        self.prompt = None;
        self.dirty = true;
        let challenge = &self.request.challenge;

        match Helper::start(
            &challenge.users[self.user].login,
            &challenge.cookie,
            signals,
        ) {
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
                    stilra_log::info!("auth", "authentication prompt ready");
                }
                Event::Error(text) => {
                    self.answer.clear();
                    self.notice_kind = NoticeKind::Error;
                    self.notice = text;
                }
                Event::Notice(text) => {
                    if !text
                        .trim()
                        .trim_end_matches('.')
                        .eq_ignore_ascii_case("Authorize this change")
                    {
                        self.notice_kind = NoticeKind::Info;
                        self.notice = text;
                    }
                }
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

    fn activate(&mut self, control: usize) {
        match control {
            0 => self.details.toggle(monotonic_ns(), self.duration_ns),
            1 if self.request.challenge.users.len() > 1 => {
                self.picker = Some(self.user);
            }
            2 | 4 if self.can_submit() => {
                self.prompt = None;

                if self.helper.as_mut().is_none_or(|h| {
                    self.answer
                        .consume(|answer| h.submit(answer.input()))
                        .is_err()
                }) {
                    self.finish(Outcome::Failed);
                }
            }
            3 => self.finish(Outcome::Cancelled),
            _ => {}
        }

        self.dirty = true;
    }

    pub fn can_submit(&self) -> bool {
        self.prompt.is_some()
    }

    fn enabled(&self, control: usize) -> bool {
        match control {
            1 => self.request.challenge.users.len() > 1,
            4 => self.can_submit(),
            _ => true,
        }
    }

    fn pick(&mut self, index: usize, signals: &SignalWatch, poll: &Poll) {
        self.picker = None;
        self.focus = 2;

        if self.user != index {
            self.user = index;
            self.notice.clear();
            self.start(signals, poll);
        }
    }

    pub fn input(&mut self, event: Input, layout: &Layout, signals: &SignalWatch, poll: &Poll) {
        if let Some(selected) = self.picker {
            let count = self.request.challenge.users.len();

            match event {
                Input::Key(key) => match key.key {
                    KEY_ESC => self.picker = None,
                    KEY_TAB if key.mods.shift() => {
                        self.picker = Some((selected + count - 1) % count);
                    }
                    KEY_UP => self.picker = Some((selected + count - 1) % count),
                    KEY_DOWN | KEY_TAB => self.picker = Some((selected + 1) % count),
                    KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if !key.repeated => {
                        self.pick(selected, signals, poll)
                    }
                    _ => {}
                },
                Input::Pointer(PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed: true,
                    x,
                    y,
                }) => {
                    let row = layout.controls[1];

                    if row.contains(x as i32, y as i32) {
                        self.picker = Some((selected + 1) % count);
                    } else if let Some((index, _)) = layout
                        .options(selected, count)
                        .find(|(_, rect)| rect.contains(x as i32, y as i32))
                    {
                        self.pick(index, signals, poll);
                    } else {
                        self.picker = None;
                    }
                }
                _ => {}
            }

            self.dirty = true;
            return;
        }

        match event {
            Input::Key(key) => match key.key {
                KEY_ESC => self.finish(Outcome::Cancelled),
                KEY_TAB => {
                    loop {
                        self.focus = (self.focus + if key.mods.shift() { 4 } else { 1 }) % 5;

                        if self.enabled(self.focus) {
                            break;
                        }
                    }

                    self.dirty = true;
                }
                KEY_ENTER | KEY_KEYPAD_ENTER if !key.repeated => self.activate(self.focus),
                KEY_SPACE if self.focus != 2 && !key.repeated => self.activate(self.focus),
                _ if self.focus == 2 && self.prompt.is_some() => {
                    self.dirty |= text_field::key(&mut self.answer, key);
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
                    if !self.enabled(control) {
                        return;
                    }

                    self.focus = control;

                    if control != 2 {
                        self.activate(control);
                    }

                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    pub fn hit(&self, layout: &Layout, x: f64, y: f64) -> PointerHit<usize> {
        let (x, y) = (x as i32, y as i32);

        if self.outcome != Outcome::Open {
            return PointerHit::None;
        }

        if let Some(selected) = self.picker {
            let count = self.request.challenge.users.len();

            if layout.controls[1].contains(x, y) {
                return PointerHit::Action(1);
            }

            return layout
                .options(selected, count)
                .find(|(_, rect)| rect.contains(x, y))
                .map_or(PointerHit::None, |(index, _)| PointerHit::Action(5 + index));
        }

        match layout.controls.iter().position(|rect| rect.contains(x, y)) {
            Some(2) if self.prompt.is_some() => PointerHit::Text,
            Some(2) => PointerHit::None,
            Some(index) if self.enabled(index) => PointerHit::Action(index),
            _ => PointerHit::None,
        }
    }
}
