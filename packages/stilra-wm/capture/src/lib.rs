//! Capture mechanics below `wm`: client buffer targets ([`target`]) built from views
//! of `wm_buffer` data ([`client`]), damage per buffer ([`damage`]), row copies and
//! box-filter downscales into targets ([`copy`], [`scale`]), excluded-content
//! overlays ([`overlay`]), the pointer in captures ([`cursor`], [`stream_cursor`]),
//! share buffer rings ([`ring`]), their slot writes ([`placement`], [`slot`]), the
//! worker thread that copies ([`jobs`]), screencopy frame objects ([`frame`],
//! [`content`], [`times`]), trace rows ([`trace`]) and the identity of clients that
//! capture directly ([`policy`]). No `wm` types and no `State`: the root's `capture`
//! module keeps sessions, streams, pacing and the State glue, and hands these
//! borrowed frames, layouts and buffer views.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod client;
pub mod content;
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
pub mod times;
pub mod trace;
