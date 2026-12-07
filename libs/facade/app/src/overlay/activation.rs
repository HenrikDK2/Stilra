use stilra_wlclient::{activation::Activation, monotonic_ns};

use super::Overlay;

// Bound teardown if the compositor cannot answer the activation request.
const TOKEN_TIMEOUT_NS: u64 = 100_000_000;

impl Overlay {
    pub(super) fn request_activation(&mut self, app_id: &str) -> Option<u64> {
        self.activation.as_ref()?.request(
            self.seat.wl_seat()?,
            self.seat.serial(),
            Some(self.view.as_ref()?.surface()),
            app_id,
            |window, token| window.activation_reply = Some(token.to_owned()),
        );
        Some(monotonic_ns() + TOKEN_TIMEOUT_NS)
    }
}

pub(super) type Protocol = Activation<Overlay>;

stilra_wlclient::delegate_activation!(Overlay);
