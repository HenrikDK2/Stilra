//! Session program mechanics below `wm`: resolving, starting, respawning and reaping
//! the programs a session runs (terminal, launcher, `spawn` bindings, bell, layout
//! indicators, companions, polkit agent, `wm-portal`, screenshot tool), their
//! environment and activation tokens ([`spawn`]), the greeter ([`greeter`]), realtime
//! scheduling of the main loop ([`latency`]) and parts of idle tracking ([`idle`]). No
//! `wm` types and no `State`: the root's `session` module keeps the idle timer and what
//! its stages do, lock, autostart and the State glue
//! (portal client marker, screenshot targets and capture origin, reap reporting).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub use wm_session_api::greeter;
pub mod idle;
pub use wm_session_api::latency;
pub mod report;
pub mod spawn;
