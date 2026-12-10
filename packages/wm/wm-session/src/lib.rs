//! Session program mechanics below `wm`: resolving, starting, respawning and reaping
//! the programs a session runs (terminal, launcher, `spawn` bindings, bell, layout
//! indicators, companions, polkit agent, `wm-portal`, screenshot tool), their
//! environment and activation tokens ([`spawn`]). No `wm` types and no `State`: the
//! root's `session` module keeps idle, lock, greeter, autostart and the State glue
//! (portal client marker, screenshot targets and capture origin, reap reporting).

#![forbid(unsafe_code)]

pub mod report;
pub mod spawn;
