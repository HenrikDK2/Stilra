//! The D-Bus side of a screenshot: the Screenshot call and its Request.
use super::{
    Env, Outcome, Screenshots,
    job::{Origin, Stage},
};

use crate::permissions::grants::source::{SOURCE_MONITOR, SOURCE_WINDOW};
use crate::picker::{PickKind, PickRequest};
use crate::screencast::{REQUEST, response_other};
use wm_portal_core::capture::Key;

use std::io;
use stilra_dbus::{Message, Value};

/// `target` option bits, as in `AvailableTargets`.
const TARGET_SCREEN: u32 = 1;
const TARGET_WINDOW: u32 = 2;
const TARGET_AREA: u32 = 4;

/// Parsed Screenshot options.
struct Options {
    interactive: bool,
    /// `target` mask the app prefers; 0: none.
    target: u32,
    /// `clipboard` (wm extension): also copy the PNG to the clipboard.
    clipboard: bool,
}

impl Options {
    /// `None` when an option has the wrong type.
    fn parse(options: &Value) -> Option<Self> {
        let options = options.as_dict_sv().ok()?;

        let interactive = match options.get("interactive") {
            None => false,
            Some(Value::Bool(interactive)) => *interactive,
            Some(_) => return None,
        };

        let target = match options.get("target") {
            None => 0,
            Some(Value::U32(target)) => *target,
            Some(_) => return None,
        };

        let clipboard = match options.get("clipboard") {
            None => false,
            Some(Value::Bool(clipboard)) => *clipboard,
            Some(_) => return None,
        };

        Some(Self {
            interactive,
            target,
            clipboard,
        })
    }
}

/// Source types the picker offers for a `target` mask; none or mixed: all.
fn picker_types(target: u32) -> u32 {
    let screens = target & (TARGET_SCREEN | TARGET_AREA) != 0;
    let windows = target & TARGET_WINDOW != 0;

    match (screens, windows) {
        (true, false) => SOURCE_MONITOR,
        (false, true) => SOURCE_WINDOW,
        _ => SOURCE_MONITOR | SOURCE_WINDOW,
    }
}

impl Screenshots {
    pub fn close_all(&mut self, env: &mut Env) -> io::Result<()> {
        while let Some(key) = self.jobs.last().map(|job| job.key) {
            self.cancel(key, env)?;
        }

        Ok(())
    }

    fn cancel(&mut self, key: Key, env: &mut Env) -> io::Result<()> {
        env.picker.close(key);
        self.finish(key, Outcome::Cancelled, env)
    }

    /// The call is a Screenshot method or a Request on one of our jobs.
    pub fn handles(&self, call: &Message) -> bool {
        match call.interface.as_deref() {
            Some(super::INTERFACE) => true,
            Some(REQUEST) => call
                .path
                .as_deref()
                .is_some_and(|path| self.job_of_handle(path).is_some()),
            _ => false,
        }
    }

    fn job_of_handle(&self, handle: &str) -> Option<Key> {
        self.jobs
            .iter()
            .find(|job| job.origin.handle() == handle)
            .map(|job| job.key)
    }

    /// Handles a call [`handles`](Self::handles) accepted.
    pub fn call(&mut self, call: &Message, env: &mut Env) -> io::Result<()> {
        let member = call.member.as_deref().unwrap_or("");

        match (call.interface.as_deref(), member, call.body.as_slice()) {
            (
                Some(super::INTERFACE),
                "Screenshot",
                [Value::Path(handle), Value::String(app_id), _, options],
            ) => self.screenshot(call, handle, app_id, options, env),
            (
                Some(super::INTERFACE),
                "PickColor",
                [Value::Path(handle), Value::String(app_id), _, _options],
            ) => self.pick_color(call, handle, app_id, env),
            (Some(super::INTERFACE), _, _) => env.bus.send(response_other(call)),
            (Some(REQUEST), "Close", []) => {
                let handle = call.path.as_deref().unwrap_or("");

                if let Some(key) = self.job_of_handle(handle) {
                    self.cancel(key, env)?;
                }

                env.bus.send(call.reply(vec![]))
            }
            _ => env.bus.send(call.error(
                "org.freedesktop.DBus.Error.InvalidArgs",
                "unknown method or arguments",
            )),
        }
    }

    fn screenshot(
        &mut self,
        call: &Message,
        handle: &str,
        app_id: &str,
        options: &Value,
        env: &mut Env,
    ) -> io::Result<()> {
        let options = Options::parse(options);

        let (true, Some(options)) = (env.wm, options) else {
            return env.bus.send(response_other(call));
        };

        let origin = Origin::Request {
            call: Box::new(call.clone()),
            handle: handle.into(),
            copy: options.clipboard,
        };

        let key = self.new_job(origin, app_id.into(), Stage::Picking);

        if options.interactive {
            env.picker.open(PickRequest {
                ticket: key,
                kind: PickKind::Screenshot,
                app_id: app_id.into(),
                types: picker_types(options.target),
                preselect: None,
                remember: false,
            });

            Ok(())
        } else {
            self.locate(key, None, env)
        }
    }
}
