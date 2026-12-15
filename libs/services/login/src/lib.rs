//! Session, brightness and sleep controls for systemd-logind.
#![forbid(unsafe_code)]

mod accounts;
mod call;
pub mod greeter;
mod seat;
mod session;

pub use accounts::Accounts;
pub use call::{PendingRequest, PowerAction, Request, RequestKind};
pub use seat::{DeviceEvent, DeviceId, Seat};
pub use session::{SessionBuilder, SessionControl, SessionEvent};

const SERVICE: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";
const AUTO_SESSION: &str = "/org/freedesktop/login1/session/auto";
