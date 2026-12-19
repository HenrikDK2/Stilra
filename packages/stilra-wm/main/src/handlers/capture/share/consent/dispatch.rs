//! Wayland dispatch and display helpers for `wm_share_consent_v1`.

use super::{
    Answer, Origin, State, WmShareConsentV1,
    consent::{self},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, WEnum};

pub(super) fn origin_exe(client: &Client) -> String {
    client
        .get_data::<Origin>()
        .map(|origin| origin.exe.clone())
        .unwrap_or_default()
}

pub(super) fn answer_name(answer: Answer) -> &'static str {
    match answer {
        Answer::Once => "once",
        Answer::Session => "session",
        Answer::Always => "always",
        Answer::Deny => "deny",
        _ => "deny",
    }
}

impl Dispatch<WmShareConsentV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &WmShareConsentV1,
        request: consent::Request,
        _: &(),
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
        _: &(),
    ) {
        state.finish_consent(object, Answer::Deny, false);
    }
}
