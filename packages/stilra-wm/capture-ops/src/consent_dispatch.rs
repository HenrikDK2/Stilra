//! `wm_share_consent_v1`: the portal's answer to a consent dialog (`capture/consent.rs`).

use crate::consent::ConsentRequests as _;
use crate::user_data::Data;
use stilra_protocols::server::share::wm_share_consent_v1::{
    self as consent, Answer, WmShareConsentV1,
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, WEnum};
use wm_state::State;

impl Dispatch<WmShareConsentV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &WmShareConsentV1,
        request: consent::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let consent::Request::Answer { answer } = request else {
            return;
        };

        let answer = match answer {
            WEnum::Value(answer) => answer,
            WEnum::Unknown(_) => Answer::Deny,
        };

        state.finish_consent(object, answer, true);
    }

    /// The portal went away without answering: deny, without refusing later sessions.
    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &WmShareConsentV1,
        _: &Data<()>,
    ) {
        state.finish_consent(object, Answer::Deny, false);
    }
}
