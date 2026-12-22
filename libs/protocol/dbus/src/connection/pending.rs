//! Calls awaiting a reply, so a reply from the wrong peer is dropped on arrival.
use crate::{Kind, Message};
use std::collections::BTreeMap;

const BUS_NAME: &str = "org.freedesktop.DBus";
const NO_REPLY_EXPECTED: u8 = 1;
/// Unanswered calls remembered; the oldest are forgotten first.
const MAX_PENDING: usize = 4096;

/// Destination of each sent call that expects a reply, by serial.
#[derive(Default)]
pub(super) struct Pending(BTreeMap<u32, String>);

impl Pending {
    pub(super) fn sent(&mut self, serial: u32, message: &Message) {
        if message.kind != Kind::Call || message.flags & NO_REPLY_EXPECTED != 0 {
            return;
        }

        let Some(destination) = &message.destination else {
            return;
        };

        if self.0.len() >= MAX_PENDING {
            self.0.pop_first();
        }

        self.0.insert(serial, destination.clone());
    }

    /// Whether `message` may reach the caller. Replies to our calls must come from the
    /// destination's unique name (any unique name for a well-known destination, whose
    /// owner trackers check separately), the bus for bus calls, or the bus as an error.
    /// Signals and calls lose a reply serial: callers would take one for their answer.
    pub(super) fn accept(&mut self, message: &mut Message) -> bool {
        if !matches!(message.kind, Kind::Return | Kind::Error) {
            message.reply_serial = None;
            return true;
        }

        let Some(serial) = message.reply_serial else {
            return true;
        };

        let Some(destination) = self.0.get(&serial) else {
            return true;
        };

        let sender = message.sender.as_deref();
        let genuine = match sender {
            None => false,
            Some(BUS_NAME) => message.kind == Kind::Error || destination == BUS_NAME,
            Some(sender) if destination.starts_with(':') => sender == destination,
            Some(sender) => destination != BUS_NAME && sender.starts_with(':'),
        };

        if genuine {
            self.0.remove(&serial);
        } else {
            stilra_log::warn!(
                "dbus",
                "dropped reply to serial {serial} from {sender:?}, expected {destination}"
            );
        }

        genuine
    }
}
