//! What a stream's client hears when its buffers fail or it stops.

use crate::{stream::Stream, trace::StopReason};
use stilra_protocols::server::share::{
    wm_share_pool_v1::CaptureError, wm_share_session_v1::Reason,
};

/// Report every armed slot as stale.
pub fn fail_pending(stream: &mut Stream) {
    let (Some(ring), Some(pool)) = (&mut stream.ring, &stream.pool) else {
        return;
    };

    for slot in ring.disarm_all() {
        pool.capture_failed(slot, CaptureError::Stale);
    }
}

pub fn protocol_reason(reason: StopReason) -> Reason {
    match reason {
        StopReason::Client => Reason::Client,
        StopReason::User => Reason::User,
        StopReason::Version => Reason::Version,
        StopReason::SourceGone => Reason::SourceGone,
        StopReason::Error => Reason::Error,
        StopReason::Denied => Reason::Denied,
    }
}
