//! Consent answers release only requests for the selected source or permission.
use std::{
    os::unix::net::UnixStream,
    sync::{Arc, atomic::Ordering},
};
use stilra_protocols::server::share::wm_share_consent_v1::Answer;
use stilra_protocols::server::share::wm_share_v1::{SourceKind, WmShareV1};
use wayland_server::{Client, Display};
use wm::testing::internals::user_data::Data;
use wm_capture::content::Content;
use wm_capture_model::Source;
use wm_capture_model::consent::MAX_PENDING_LISTS;
use wm_capture_model::trace::StopReason;
use wm_capture_ops::consent::*;
use wm_capture_ops::lifecycle::CaptureLifecycle as _;
use wm_capture_ops::policy::{CapturePolicy as _, Grant, List, Origin, Verdict};
use wm_capture_ops::share::Bind;
use wm_state::State;

type ExtList = wayland_protocols::ext::foreign_toplevel_list::v1::server::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1;

struct ConsentCase {
    display: Display<State>,
    state: State,
    client: Client,
    _peers: Vec<UnixStream>,
}

impl ConsentCase {
    fn new() -> Self {
        let (harness, peer) = wm::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        state.consent.policy.default = wm_core::config::Direct::Ask;
        let mut handle = display.handle();
        let (server, client_peer) = UnixStream::pair().unwrap();
        let origin = Origin::new(&server, &state.consent.policy);
        let client = handle.insert_client(server, Arc::new(origin)).unwrap();
        let (server, portal_peer) = UnixStream::pair().unwrap();
        let portal = handle
            .insert_client(server, Arc::new(wm_window::spawn::PortalPeer))
            .unwrap();
        let data = Arc::new(Bind::default());
        data.ready.store(true, Ordering::Relaxed);
        let bind = portal
            .create_resource::<WmShareV1, _, State>(
                &handle,
                5,
                wm_capture_proto::Data(Arc::clone(&data)),
            )
            .unwrap();
        state.consent.share.binds.push((bind, data));

        Self {
            display,
            state,
            client,
            _peers: vec![peer, client_peer, portal_peer],
        }
    }

    fn capture(&mut self, source: Source, label: &str) -> u32 {
        let id = self.state.capture.allocate_id();
        self.state
            .start_capture(id, None, Content::Output { cursor: false }, None);
        let kind = match source {
            Source::Output(_) => SourceKind::Output,
            Source::Toplevel { .. } => SourceKind::Toplevel,
        };
        let subject = Subject {
            permission: Permission::Source(source),
            kind,
            label,
        };
        self.state.hold(
            &self.client,
            &self.display.handle(),
            Held::Session(id),
            &subject,
        );

        id
    }

    fn list(&mut self) -> List {
        let handle = self.display.handle();
        let list = self
            .client
            .create_resource::<ExtList, _, State>(&handle, 1, Data(()))
            .unwrap();
        let list = List::Ext(list);
        self.state.gate_list(&self.client, &handle, &list);
        list
    }

    fn allow_first(&mut self) {
        let consent = self.state.consent.pending[0].consent.clone();
        self.state.finish_consent(&consent, Answer::Once, true);
    }

    fn held(&mut self, id: u32) -> bool {
        self.state.capture.session_mut(id).unwrap().held
    }
}

#[stilra_unit::test]
fn allow_once_keeps_same_title_windows_and_remapped_sources_held() {
    let first = Source::Toplevel {
        surface: 1,
        generation: 1,
    };
    for other in [
        Source::Toplevel {
            surface: 2,
            generation: 1,
        },
        Source::Toplevel {
            surface: 1,
            generation: 2,
        },
    ] {
        let mut case = ConsentCase::new();
        let approved = case.capture(first, "Notes");
        let separate = case.capture(other, "Notes");
        case.allow_first();
        assert!(!case.held(approved));
        assert!(case.held(separate), "another window needs its own answer");
        assert_eq!(case.state.consent.pending.len(), 1);
    }
}

#[stilra_unit::test]
fn allow_once_keeps_same_label_outputs_held() {
    let mut case = ConsentCase::new();
    let approved = case.capture(Source::Output(1), "Output");
    let separate = case.capture(Source::Output(2), "Output");
    case.allow_first();
    assert!(!case.held(approved));
    assert!(case.held(separate), "another output needs its own answer");
}

#[stilra_unit::test]
fn allow_once_for_an_untitled_window_does_not_release_the_toplevel_list() {
    let mut case = ConsentCase::new();
    let approved = case.capture(
        Source::Toplevel {
            surface: 1,
            generation: 1,
        },
        "",
    );
    let list = case.list();
    case.allow_first();
    assert!(!case.held(approved));
    assert!(
        !case.state.consent.policy.lists(&list),
        "listing is a separate permission"
    );
}

#[stilra_unit::test]
fn one_answer_releases_repeated_requests_for_the_exact_source() {
    let mut case = ConsentCase::new();
    let source = Source::Toplevel {
        surface: 1,
        generation: 1,
    };
    let first = case.capture(source, "Notes");
    let renamed = case.capture(source, "Saved Notes");
    case.allow_first();
    assert!(!case.held(first));
    assert!(
        !case.held(renamed),
        "a changed title is still the same source"
    );
    assert!(case.state.consent.pending.is_empty());
}

impl ConsentCase {
    fn answer_first(&mut self, answer: Answer) {
        let consent = self.state.consent.pending[0].consent.clone();
        self.state.finish_consent(&consent, answer, true);
    }
}

#[stilra_unit::test]
fn list_answers_never_allow_pixel_capture() {
    for answer in [Answer::Session, Answer::Always] {
        let mut case = ConsentCase::new();
        let list = case.list();
        case.answer_first(answer);

        assert!(
            case.state.consent.policy.lists(&list),
            "the answer releases the list"
        );
        let client = case.client.clone();
        assert!(
            case.state.admit_for(&client, Grant::List) == Verdict::Allow,
            "later lists of this connection need no dialog"
        );
        assert!(
            case.state.admit(&client) == Verdict::Ask,
            "listing windows must not grant screen or window capture"
        );
        assert!(
            case.state.admit_for(&client, Grant::Cursor) == Verdict::Ask,
            "listing windows must not grant the pointer"
        );
        let later = case.list();
        assert!(
            case.state.consent.policy.lists(&later),
            "a later list is not gated"
        );
        assert!(
            case.state.consent.pending.is_empty(),
            "nor asked about again"
        );
    }
}

#[stilra_unit::test]
fn pointer_answers_never_allow_pixel_capture_or_listing() {
    for answer in [Answer::Session, Answer::Always] {
        let mut case = ConsentCase::new();
        let id = case.state.capture.allocate_id();
        case.state.start_capture(id, None, Content::Cursor, None);
        let subject = Subject {
            permission: Permission::Cursor,
            kind: SourceKind::Output,
            label: "Output",
        };
        let handle = case.display.handle();
        case.state
            .hold(&case.client, &handle, Held::Session(id), &subject);
        case.answer_first(answer);

        let client = case.client.clone();
        assert!(!case.held(id));
        assert!(case.state.admit_for(&client, Grant::Cursor) == Verdict::Allow);
        assert!(
            case.state.admit(&client) == Verdict::Ask,
            "pointer consent must not grant pixel capture"
        );
        assert!(case.state.admit_for(&client, Grant::List) == Verdict::Ask);
    }
}

#[stilra_unit::test]
fn capture_session_answer_still_covers_listing_and_pointer() {
    let mut case = ConsentCase::new();
    let approved = case.capture(Source::Output(1), "Output");
    case.answer_first(Answer::Session);

    let client = case.client.clone();
    assert!(!case.held(approved));
    for grant in [Grant::Capture, Grant::Cursor, Grant::List] {
        assert!(case.state.admit_for(&client, grant) == Verdict::Allow);
    }
}

#[stilra_unit::test]
fn ending_held_session_cancels_zombie_consent_modal() {
    let mut case = ConsentCase::new();
    let id = case.capture(Source::Output(1), "Output");
    assert_eq!(case.state.consent.pending.len(), 1);

    case.state.end_capture(id, StopReason::Client);
    assert!(
        case.state.consent.pending.is_empty(),
        "consent modal must not outlive its only held session"
    );
}

#[stilra_unit::test]
fn pending_lists_are_deduplicated_and_capped() {
    let mut case = ConsentCase::new();
    let first = case.list();
    let subject = Subject {
        permission: Permission::List,
        kind: SourceKind::Toplevel,
        label: "",
    };
    let handle = case.display.handle();
    for _ in 0..4 {
        case.state
            .hold(&case.client, &handle, Held::List(first.clone()), &subject);
    }
    assert_eq!(case.state.consent.pending[0].lists.len(), 1);

    for _ in 0..(MAX_PENDING_LISTS + 8) {
        let _ = case.list();
    }
    assert_eq!(case.state.consent.pending[0].lists.len(), MAX_PENDING_LISTS);
}
