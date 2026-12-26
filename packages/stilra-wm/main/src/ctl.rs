//! The running compositor behind the `wm-ctl` control socket: [`Live`] implements its target.

mod live;
mod live_facts;
mod live_hdr;
mod live_output;
pub(crate) use wm_ctl::{Endpoint, TOKEN, hdr, run};
pub(crate) use wm_kms::persist;
pub(crate) use wm_kms_api::report;

pub(crate) use live::Live;
