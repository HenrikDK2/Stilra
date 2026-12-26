//! Popup expiry policy: urgency defaults, client timeout limits, sticky rules.

use crate::Policy;

/// Timeout value that asks the server to choose.
pub(crate) const SERVER_DEFAULT: i32 = -1;
const URGENCY_LOW: u8 = 0;
const URGENCY_CRITICAL: u8 = 2;
const CLIENT_MIN_MS: i32 = 1500;
const CLIENT_MAX_MS: i32 = 60_000;

/// Which client requests for "never expire" (timeout 0) are honored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sticky {
    /// Critical, resident and progress notifications only.
    Critical,
    Always,
    Never,
}

impl Policy {
    /// Popup lifetime in milliseconds for a `Notify` timeout; 0 stays until dismissed.
    pub(crate) fn delay_ms(&self, timeout: i32, urgency: u8, keeps: bool) -> i32 {
        let by_urgency = match urgency {
            URGENCY_LOW => self.timeout_low,
            URGENCY_CRITICAL => self.timeout_critical,
            _ => self.timeout_ms,
        };

        match timeout {
            SERVER_DEFAULT => by_urgency,
            0 => {
                let sticky = match self.sticky {
                    Sticky::Always => true,
                    Sticky::Critical => urgency == URGENCY_CRITICAL || keeps,
                    Sticky::Never => false,
                };

                if sticky { 0 } else { by_urgency }
            }
            explicit if self.honor_exact => explicit,
            explicit => explicit.clamp(CLIENT_MIN_MS, CLIENT_MAX_MS),
        }
    }
}

#[test]
fn arrivals_and_replacements_during_a_long_hover_count_down_after_resume() {
    use crate::{NAME, Notifications, notifications::PATH, strings};
    use std::time::Duration;
    use stilra_dbus::{Message, Value};

    let mut notes = Notifications::default();
    let mut call = Message::call(
        NAME,
        PATH,
        NAME,
        "Notify",
        vec![
            Value::String("Messages".into()),
            Value::U32(0),
            Value::String(String::new()),
            Value::String("Conversation".into()),
            Value::String(String::new()),
            strings(&[]),
            Value::dict_sv([]),
            Value::I32(4000),
        ],
    );
    call.sender = Some(":1.100".into());
    let now = stilra_sys::time::instant();
    let lifetime = Duration::from_secs(4) / stilra_os_api::time::scale();
    let hover = Duration::from_secs(10);

    for resume in [now - hover, now] {
        notes.hold_toasts(false, true, resume - hover);
        notes.handle(&call, &mut vec![]);
        assert!(notes.deadline().is_none());
        let toast = notes.toasts().next().unwrap();
        assert_eq!(notes.time_left(toast, resume), Some(1.0));
        call.body[1] = Value::U32(toast.id);
        notes.hold_toasts(false, false, resume);
        let toast = notes.toasts().next().unwrap();
        assert_eq!(notes.deadline(), Some(resume + lifetime));
        assert_eq!(notes.time_left(toast, resume + lifetime / 2), Some(0.5));
        assert_eq!(notes.time_left(toast, resume + lifetime), Some(0.0));
        assert_eq!(notes.history().len(), 1);
    }
}

#[test]
fn an_empty_or_sticky_only_stack_has_no_deadline_and_nothing_counting() {
    use crate::{NAME, Notifications, notifications::PATH, strings};
    use stilra_dbus::{Message, Value};

    let notify = |timeout: i32, urgency: u8| {
        let mut call = Message::call(
            NAME,
            PATH,
            NAME,
            "Notify",
            vec![
                Value::String("Idle".into()),
                Value::U32(0),
                Value::String(String::new()),
                Value::String("Title".into()),
                Value::String(String::new()),
                strings(&[]),
                Value::dict_sv([("urgency".into(), Value::Byte(urgency))]),
                Value::I32(timeout),
            ],
        );
        call.sender = Some(":1.100".into());
        call
    };
    let mut notes = Notifications::default();

    // Nothing to show: the daemon's loop arms no timer and the bar does not tick.
    assert!(notes.deadline().is_none() && !notes.counting());

    // A critical toast stays until dismissed: visible, but no expiry and no countdown.
    notes.handle(&notify(0, URGENCY_CRITICAL), &mut vec![]);
    assert_eq!(notes.toasts().count(), 1);
    assert!(notes.deadline().is_none() && !notes.counting());

    // A timed toast arms exactly one deadline and starts the countdown.
    notes.handle(&notify(4000, 1), &mut vec![]);
    assert!(notes.deadline().is_some() && notes.counting());

    // Holding freezes both again.
    notes.hold_toasts(false, true, stilra_sys::time::instant());
    assert!(notes.deadline().is_none() && !notes.counting());
}

#[test]
fn privacy_hold_hides_toasts_and_new_arrivals_until_later_ones() {
    use crate::{NAME, Notifications, notifications::PATH, strings};
    use stilra_dbus::{Message, Value};

    let notify = |sender: &str| {
        let mut call = Message::call(
            NAME,
            PATH,
            NAME,
            "Notify",
            vec![
                Value::String("Messages".into()),
                Value::U32(0),
                Value::String(String::new()),
                Value::String("Conversation".into()),
                Value::String(String::new()),
                strings(&[]),
                Value::dict_sv([]),
                Value::I32(4000),
            ],
        );
        call.sender = Some(sender.into());
        call
    };

    let mut notes = Notifications::default();
    notes.handle(&notify(":1.100"), &mut vec![]);
    assert_eq!(notes.toasts().count(), 1);
    assert!(notes.deadline().is_some());

    let now = stilra_sys::time::instant();
    notes.hold_toasts(true, false, now);
    assert_eq!(notes.toasts().count(), 0, "a held toast is not shown");

    notes.handle(&notify(":1.101"), &mut vec![]);
    assert_eq!(notes.toasts().count(), 0);
    assert_eq!(notes.history().len(), 2, "both stay in the history");

    notes.hold_toasts(false, false, now);
    assert_eq!(
        notes.toasts().count(),
        0,
        "toasts suppressed under privacy stay hidden"
    );
    notes.handle(&notify(":1.102"), &mut vec![]);
    assert_eq!(notes.toasts().count(), 1);
}
