//! Ask for a decision on behalf of the frontend, which owns permission storage.
use super::{OBJECT_PATH, Portal};
use crate::picker::{AccessOutcome, AccessRequest};
use std::io;
use stilra_dbus::{Interface, Message, MethodError, Value};

pub(super) const INTERFACE: &str = "org.freedesktop.impl.portal.Access";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";

pub(super) fn interface() -> Interface {
    let mut interface = Interface::default();

    // The portal routes this method asynchronously before ObjectServer dispatch.
    interface
        .method("AccessDialog", "osssssa{sv}", "ua{sv}", |_| {
            Err(MethodError {
                name: "org.freedesktop.DBus.Error.Failed".into(),
                message: "access dialog unavailable".into(),
            })
        })
        .expect("valid AccessDialog signatures");

    interface
}

fn response(call: &Message, outcome: AccessOutcome) -> Message {
    let code = match outcome {
        AccessOutcome::Granted => 0,
        AccessOutcome::Denied => 1,
        AccessOutcome::Unavailable => 2,
    };

    call.reply(vec![Value::U32(code), Value::dict_sv([])])
}

impl Portal {
    pub(super) fn handles_access(&self, call: &Message) -> bool {
        match call.interface.as_deref() {
            Some(INTERFACE) => true,
            Some(REQUEST) => call
                .path
                .as_deref()
                .is_some_and(|handle| self.access.contains_key(handle)),
            _ => false,
        }
    }

    pub(super) fn access_call(&mut self, call: &Message) -> io::Result<()> {
        match (
            call.interface.as_deref(),
            call.member.as_deref(),
            call.body.as_slice(),
        ) {
            (Some(REQUEST), Some("Close"), []) => {
                if let Some(handle) = call.path.as_deref()
                    && let Some(pending) = self.access.remove(handle)
                {
                    self.picker.close_access(handle);
                    self.bus
                        .send(response(&pending, AccessOutcome::Unavailable))?;
                }

                self.bus.send(call.reply(vec![]))
            }
            (
                Some(INTERFACE),
                Some("AccessDialog"),
                [
                    Value::Path(handle),
                    Value::String(_app_id),
                    Value::String(_parent),
                    Value::String(title),
                    Value::String(subtitle),
                    Value::String(body),
                    options,
                ],
            ) if call.path.as_deref() == Some(OBJECT_PATH) => {
                let options = match options.as_dict_sv() {
                    Ok(options) => options,
                    Err(_) => return self.bus.send(call.error(INVALID_ARGS, "expected options")),
                };

                // A request with extra choices needs controls that show those choices.
                let binary = match options.get("choices") {
                    None => true,
                    Some(Value::Array(_, choices)) => choices.is_empty(),
                    _ => false,
                };

                if !binary || self.access.contains_key(handle) {
                    return self.bus.send(response(call, AccessOutcome::Unavailable));
                }

                let label = |key, fallback: &str| match options.get(key) {
                    Some(Value::String(text)) if !text.is_empty() => text.clone(),
                    _ => fallback.to_owned(),
                };

                let request = AccessRequest {
                    handle: handle.clone(),
                    title: title.clone(),
                    subtitle: subtitle.clone(),
                    body: body.clone(),
                    deny: label("deny_label", "Deny"),
                    grant: label("grant_label", "Allow"),
                };

                if !self.picker.open_access(request) {
                    return self.bus.send(response(call, AccessOutcome::Unavailable));
                }

                self.access.insert(handle.clone(), call.clone());

                Ok(())
            }
            _ => self
                .bus
                .send(call.error(INVALID_ARGS, "unknown method or arguments")),
        }
    }

    pub(super) fn access_dialogs(&mut self) -> io::Result<()> {
        for (handle, outcome) in self.picker.take_access() {
            if let Some(call) = self.access.remove(&handle) {
                self.bus.send(response(&call, outcome))?;
            }
        }

        Ok(())
    }

    pub(super) fn access_close_all(&mut self) {
        for (handle, _) in self.access.drain() {
            self.picker.close_access(&handle);
        }
    }
}
