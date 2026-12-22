//! One ScreenCast session and its option parsing.
use crate::permissions::grants::{self, Persist, source::Selection};
use stilra_dbus::{Message, Value};

pub const CURSOR_HIDDEN: u32 = 1;

/// Options from SelectSources (phase1 `## Screen sharing`, `### Restore data`).
#[derive(Clone, Debug)]
pub struct SourceRequest {
    pub types: u32,
    pub cursor_mode: u32,
    /// persist_mode the app asked for: 0, 1 or 2.
    pub persist_mode: u32,
    /// Grant id from well-formed `wm` restore_data.
    pub restore: Option<String>,
}

impl SourceRequest {
    /// `None` when an option has the wrong type or asks for something this
    /// portal does not offer.
    pub fn parse(options: &Value, available_types: u32, cursor_modes: u32) -> Option<Self> {
        let options = options.as_dict_sv().ok()?;

        let number = |key: &str, default: u32| match options.get(key) {
            None => Some(default),
            Some(Value::U32(number)) => Some(*number),
            Some(_) => None,
        };

        let types = number("types", crate::permissions::grants::source::SOURCE_MONITOR)?;
        let cursor_mode = number("cursor_mode", CURSOR_HIDDEN)?;
        let persist_mode = number("persist_mode", 0)?;
        let restore = options
            .get("restore_data")
            .and_then(|data| grants::restore_id(data));

        let valid_types = types != 0 && types & !available_types == 0;
        let valid_cursor = cursor_mode.is_power_of_two() && cursor_mode & cursor_modes != 0;

        if !valid_types || !valid_cursor || persist_mode > 2 {
            return None;
        }

        Some(Self {
            types,
            cursor_mode,
            persist_mode,
            restore,
        })
    }
}

/// A Start call waiting for the picker or the stream handoff.
pub struct PendingStart {
    pub call: Message,
    /// Request object path; Request.Close on it cancels the start.
    pub handle: String,
    pub selection: Option<Selection>,
    /// Result persist_mode: min(requested, user or grant choice).
    pub persist: Option<Persist>,
    /// Restored grant id; a new id is drawn on success otherwise.
    pub grant: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Created,
    Selected,
    Picking,
    Starting,
    Started,
}

pub struct Session {
    pub ticket: u64,
    pub app_id: String,
    pub frontend: String,
    pub phase: Phase,
    pub request: Option<SourceRequest>,
    pub pending: Option<PendingStart>,
}

impl Session {
    pub fn new(ticket: u64, app_id: String, frontend: String) -> Self {
        Self {
            ticket,
            app_id,
            frontend,
            phase: Phase::Created,
            request: None,
            pending: None,
        }
    }

    /// Remember is offered only with an app key and a persist request.
    pub fn remember_allowed(&self, remember_enabled: bool) -> bool {
        let requested = self
            .request
            .as_ref()
            .is_some_and(|request| request.persist_mode > 0);

        remember_enabled && requested && !self.app_id.is_empty()
    }

    /// min(requested persist_mode, choice); `None` means persist_mode 0.
    pub fn persist(&self, choice: u32, remember_enabled: bool) -> Option<Persist> {
        if !self.remember_allowed(remember_enabled) {
            return None;
        }

        let requested = self
            .request
            .as_ref()
            .map_or(0, |request| request.persist_mode);

        Persist::from_mode(requested.min(choice))
    }
}

/// `(response, results)` reply to an impl.portal method call.
pub fn response(call: &Message, code: u32, results: Vec<(String, Value)>) -> Message {
    call.reply(vec![Value::U32(code), Value::dict_sv(results)])
}

pub const RESPONSE_SUCCESS: u32 = 0;
pub const RESPONSE_CANCELLED: u32 = 1;
pub const RESPONSE_OTHER: u32 = 2;
