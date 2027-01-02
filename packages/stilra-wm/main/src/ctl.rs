//! The running compositor behind the `wm-ctl` control socket: [`Live`] implements its target.

pub(crate) mod live;
mod live_facts;
mod live_hdr;
mod live_output;
pub(crate) use wm_ctl::{Endpoint, TOKEN, run};

pub(crate) use live::Live;
