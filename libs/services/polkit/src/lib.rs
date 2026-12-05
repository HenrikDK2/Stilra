//! Wire protocol and helper lifecycle for a session authentication agent.
pub mod authority;
pub mod helper;
pub mod identity;
pub mod registration;

pub const SERVICE: &str = "org.freedesktop.PolicyKit1";
pub const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
pub const PATH: &str = "/org/stilra/PolicyKit1/AuthenticationAgent";
pub const CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
pub const FAILED: &str = "org.freedesktop.PolicyKit1.Error.Failed";
