use crate::{Connection, Kind, Message, Proxy, Value, wait_reply};
use std::num::NonZeroU64;
use stilra_sys::scheduling;

const SERVICE: &str = "org.freedesktop.RealtimeKit1";
const PROXY: Proxy<'_> = Proxy::new("/org/freedesktop/RealtimeKit1", SERVICE);
const NICE: i32 = -5;
const TIMEOUT_NS: u64 = 250_000_000;

/// Scheduling priority acquired for a latency-sensitive thread at startup.
/// ```no_run
/// let priority = stilra_dbus::LatencyPriority::request();
/// println!("{priority:?}");
/// ```
#[derive(Debug)]
pub enum LatencyPriority {
    RealtimeKitRoundRobin,
    RealtimeKitHigh,
    Nice,
    Unchanged,
}

impl LatencyPriority {
    /// Request a modest nice boost; realtime scheduling is never implicit.
    pub fn request() -> Self {
        Self::request_with_realtime(false)
    }

    /// Allow minimum round-robin priority only when explicitly requested.
    pub fn request_with_realtime(realtime: bool) -> Self {
        // The compositor drops CAP_SYS_NICE before any D-Bus or rtkit path; never run with it.
        if stilra_sys::privilege::nice() == stilra_sys::privilege::Nice::Held {
            return Self::Unchanged;
        }

        if let Ok(mut bus) = Connection::system() {
            let tid = scheduling::thread_id();

            if realtime
                && let Some(Value::I64(max_us)) = property(&mut bus, "RTTimeUSecMax")
                && let Some(max_us) = u64::try_from(max_us).ok().and_then(NonZeroU64::new)
                && scheduling::limit_realtime_use(max_us).is_ok()
                && scheduling::guard_realtime_thread().is_ok()
                && request(&mut bus, "MakeThreadRealtime", tid, Value::U32(1))
            {
                return Self::RealtimeKitRoundRobin;
            }

            if let Some(Value::I32(minimum)) = property(&mut bus, "MinNiceLevel")
                && minimum < 0
                && request(
                    &mut bus,
                    "MakeThreadHighPriority",
                    tid,
                    Value::I32(NICE.max(minimum)),
                )
            {
                return Self::RealtimeKitHigh;
            }
        }

        if scheduling::raise_nice(NICE) {
            Self::Nice
        } else {
            Self::Unchanged
        }
    }
}

fn property(bus: &mut Connection, name: &str) -> Option<Value> {
    match reply(bus, PROXY.get(SERVICE, name))?.body.pop()? {
        Value::Variant(value) => Some(*value),
        _ => None,
    }
}

fn request(bus: &mut Connection, member: &str, tid: u64, priority: Value) -> bool {
    reply(
        bus,
        PROXY.call(SERVICE, member, vec![Value::U64(tid), priority]),
    )
    .is_some()
}

fn reply(bus: &mut Connection, call: Message) -> Option<Message> {
    wait_reply(bus, call, TIMEOUT_NS, |serial, messages| {
        messages.into_iter().find(|msg| {
            matches!(msg.kind, Kind::Return | Kind::Error) && msg.reply_serial == Some(serial)
        })
    })
    .ok()
    .filter(|reply| reply.kind == Kind::Return)
}
