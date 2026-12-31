//! Reply codes and object interfaces every portal interface shares.
use stilra_dbus::{Message, Value};

pub const REQUEST: &str = "org.freedesktop.impl.portal.Request";
pub const SESSION: &str = "org.freedesktop.impl.portal.Session";

/// `(response, results)` reply to an impl.portal method call.
pub fn response(call: &Message, code: u32, results: Vec<(String, Value)>) -> Message {
    call.reply(vec![Value::U32(code), Value::dict_sv(results)])
}

pub const RESPONSE_SUCCESS: u32 = 0;
pub const RESPONSE_CANCELLED: u32 = 1;
pub const RESPONSE_OTHER: u32 = 2;
