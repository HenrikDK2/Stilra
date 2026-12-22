//! Capture pixel mechanics below `wm`: client buffer targets ([`target`]) built from
//! views of `wm_buffer` data ([`client`]), damage per buffer ([`damage`]), row copies and
//! box-filter downscales into targets ([`copy`], [`scale`]), excluded-content
//! overlays ([`overlay`]), share buffer rings ([`ring`]), screencopy frame objects
//! ([`frame`]), capture trace rows ([`trace`]) and the identity of clients that
//! capture directly ([`policy`]). No `wm` types and no `State`: the
//! root's `capture` module keeps sessions, streams, policy, pacing and the State glue,
//! and hands these borrowed frames, layouts and buffer views.

#![forbid(unsafe_code)]

pub mod client;
pub mod copy;
pub mod cursor;
pub mod damage;
pub mod frame;
pub mod jobs;
pub mod overlay;
pub mod placement;
pub mod policy;
pub mod ring;
pub mod scale;
pub mod slot;
pub mod stream_cursor;
pub mod target;
pub mod trace;
