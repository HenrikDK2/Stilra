//! Policy for clients that capture directly (ext-image-copy-capture, wlr-screencopy,
//! ext-foreign-toplevel-list): who may capture, who is asked, who is refused.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`,
//! direct clients. The executable identifies the connecting peer. A cooperating
//! client can still share its connection with another process.

pub(crate) mod access;
mod grants;
mod identity;
mod list;
use grants::{recordable, saved_file, saved_records};
use identity::{Image, Peer};
pub(crate) use list::List;

use super::{CaptureEvent, Source, StopReason};
use crate::{handlers::share::consent::Pending, state::State, trace::Event};

use std::{
    collections::BTreeMap,
    fs,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use wayland_server::{
    Client,
    backend::{ClientData, ClientId, DisconnectReason},
};

use wm_core::config::{App, Direct, Remember, Screenshare};

/// What a new direct capture request needs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allow,
    Ask,
    Deny,
}

/// What a consent answer covers. Pixel capture includes the narrower
/// permissions; listing toplevels or following the pointer grants nothing else.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grant {
    Capture,
    Cursor,
    List,
}

impl Grant {
    const ALL: usize = 3;

    fn index(self) -> usize {
        self as usize
    }
}

#[derive(PartialEq, Eq)]
enum ClientRole {
    Public,
    Panel,
    Notifications,
    Screenshot,
    PngWriter,
}

/// Client data of every public client: its executable and what the user answered.
pub(crate) struct Origin {
    pub(crate) pid: Option<u32>,
    pub(crate) process_start_ticks: Option<u64>,
    /// `/proc/<pid>/exe` at connect time; empty when it cannot be read.
    pub(crate) exe: String,
    peer: Option<Peer>,
    grants: access::Grants,
    /// The list global is not advertised: `deny` applied when the client connected.
    list_hidden: bool,
    role: ClientRole,
    /// Allowed until the client disconnects (consent answer `session`), per [`Grant`].
    allowed: [AtomicBool; Grant::ALL],
    /// Consent was denied: later sessions stop at creation, no second dialog.
    denied: AtomicBool,
    gone: AtomicBool,
    /// Set for clients that connected through a `wp_security_context_v1` socket.
    sandbox: Option<std::sync::Arc<crate::handlers::security_context::Sandbox>>,
}

impl Origin {
    /// Marks the client as sandboxed: session-wide globals stay hidden from it.
    pub(crate) fn sandboxed(
        mut self,
        sandbox: std::sync::Arc<crate::handlers::security_context::Sandbox>,
    ) -> Self {
        self.sandbox = Some(sandbox);
        self
    }

    pub(crate) fn sandbox(&self) -> Option<&crate::handlers::security_context::Sandbox> {
        self.sandbox.as_deref()
    }

    pub(crate) fn new(stream: &UnixStream, policy: &Policy) -> Self {
        let pid = stilra_sys::peercred::peer_credentials(stream)
            .ok()
            .map(|peer| peer.pid);
        let path = pid.and_then(|pid| fs::read_link(format!("/proc/{pid}/exe")).ok());
        let invalid = path.as_ref().is_some_and(|path| path.to_str().is_none());
        let exe = path
            .and_then(|path| path.into_os_string().into_string().ok())
            .unwrap_or_default();

        let mut origin = Self {
            pid,
            grants: policy.grants.clone(),
            peer: pid.and_then(|pid| Peer::new(stream, pid, &exe)),
            process_start_ticks: pid.and_then(crate::profile::surfaces::owner_start_ticks),
            list_hidden: invalid,
            role: ClientRole::Public,
            exe,
            allowed: Default::default(),
            denied: AtomicBool::new(invalid),
            gone: AtomicBool::new(false),
            sandbox: None,
        };
        origin.list_hidden |= policy.mode(&origin) == Direct::Deny;
        origin
    }

    fn image(&self) -> Option<&Image> {
        self.peer.as_ref()?.current()
    }

    pub(crate) fn changed_image(&self) -> bool {
        self.peer.is_some() && self.image().is_none()
    }

    /// Only set on the public socket while the panel's child PID is held by wm.
    pub(crate) fn identify_panel(&mut self, pid: Option<u32>) {
        if pid.is_some() && self.pid == pid {
            self.role = ClientRole::Panel;
        }
    }

    pub(crate) fn identify_png_writer(&mut self) {
        self.role = ClientRole::PngWriter;
    }

    pub(crate) fn is_panel(&self, pid: Option<u32>) -> bool {
        self.role == ClientRole::Panel && self.pid == pid && self.sandbox.is_none()
    }

    /// Only the socketpair inherited by the explicitly launched screenshot client.
    pub(crate) fn screenshot(stream: &UnixStream, policy: &Policy) -> Self {
        Self {
            list_hidden: false,
            role: ClientRole::Screenshot,
            ..Self::new(stream, policy)
        }
    }

    /// Allow `grant` until the client disconnects; nothing broader.
    pub(crate) fn allow_for_connection(&self, grant: Grant) {
        self.allowed[grant.index()].store(true, Ordering::Relaxed);
    }

    /// Whether a `session` answer covers `grant`: its own, or pixel capture's.
    fn allowed_for_connection(&self, grant: Grant) -> bool {
        [Grant::Capture, grant]
            .iter()
            .any(|held| self.allowed[held.index()].load(Ordering::Relaxed))
    }

    pub(crate) fn deny_for_connection(&self) {
        self.denied.store(true, Ordering::Relaxed);
    }

    pub(crate) fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}

impl ClientData for Origin {
    fn initialized(&self, client: ClientId) {
        stilra_log::info!(
            "client",
            client = client,
            peer_pid = self.pid,
            exe = self.exe,
            "client connected"
        );
    }

    fn disconnected(&self, client: ClientId, reason: DisconnectReason) {
        self.gone.store(true, Ordering::Relaxed);
        stilra_log::info!(
            "client",
            client = client,
            peer_pid = self.pid,
            exe = self.exe,
            "client disconnected"
        );
        crate::diagnostics::disconnected(client, reason);
    }
}

/// Whether `ext_foreign_toplevel_list_v1` is advertised to `client`.
pub(crate) fn offers_list(client: &Client) -> bool {
    client
        .get_data::<Origin>()
        .is_none_or(|origin| !origin.list_hidden)
}

/// Rules, saved answers and the consent state of direct clients.
pub(crate) struct Policy {
    /// `screenshare.direct`, else the test override, else `ask`.
    pub(crate) default: Direct,
    /// Used while the config sets no `screenshare.direct`.
    fallback: Direct,
    remember: Remember,
    // Retain original pins across unrelated configuration reloads.
    pins: BTreeMap<String, Option<Image>>,
    grants: access::Grants,
    rules: Vec<(String, Direct)>,
    /// `panel-control = allow` app rules: executable rules that may send panel requests.
    panel_control: Vec<String>,
    /// Executables answered `always`, from `$XDG_STATE_HOME/stilra/share-direct`.
    saved: Vec<Image>,
    file: Option<PathBuf>,
    pub(crate) pending: Vec<Pending>,
    /// Lists that stay empty until their client is allowed.
    gated: Vec<List>,
    /// Bumped whenever rules or saved grants change, so cursor sessions can cache verdicts.
    pub(super) generation: u64,
}

impl Policy {
    pub(crate) fn load() -> Self {
        // Test switch: `ask`, `allow` or `deny` when the config omits `screenshare.direct`.
        let fallback = stilra_sys::fixture_var!("WM_TEST_SHARE_DIRECT")
            .and_then(|value| value.into_string().ok())
            .and_then(|word| Direct::parse(&word))
            .unwrap_or(Direct::Ask);

        let file = saved_file();

        let saved = file
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| saved_records(&text).collect())
            .unwrap_or_default();

        Self {
            default: fallback,
            fallback,
            remember: Remember::Ask,
            pins: BTreeMap::new(),
            grants: access::Grants::default(),
            rules: Vec::new(),
            panel_control: Vec::new(),
            saved,
            file,
            pending: Vec::new(),
            gated: Vec::new(),
            generation: 0,
        }
    }

    /// Applies `screenshare.direct` and the apps' `share-direct` rules; startup and every reload.
    pub(crate) fn configure(&mut self, share: &Screenshare, apps: &[App]) {
        self.generation = self.generation.wrapping_add(1);
        self.default = share.direct.unwrap_or(self.fallback);
        self.remember = share.settings.remember;

        self.configure_grants(apps);
        self.rules.clear();
        for app in apps {
            let Some(mode) = app.share_direct else {
                continue;
            };
            self.rules.push((app.pattern.clone(), mode));
            if mode != Direct::Allow
                && let Some(alias) = identity::alias(&app.pattern)
            {
                self.rules.push((alias, mode));
            }
        }
        // A more specific restriction must survive an overlapping allow.
        // perf-ok: stable sort keeps rule order within one mode.
        self.rules.sort_by_key(|(_, mode)| match mode {
            Direct::Deny => 0,
            Direct::Ask => 1,
            Direct::Allow => 2,
        });
    }

    /// Rules precede saved grants, then global policy. An unresolved allow rule
    /// cannot grant access or override a more restrictive default.
    fn mode(&self, origin: &Origin) -> Direct {
        let basename = origin.exe.rsplit('/').next().unwrap_or_default();
        for (name, mode) in &self.rules {
            if *mode == Direct::Allow && self.approved(origin, name) {
                return Direct::Allow;
            }
            if name == basename || name == &origin.exe {
                return match mode {
                    Direct::Allow if self.default == Direct::Deny => Direct::Deny,
                    Direct::Allow => Direct::Ask,
                    _ => *mode,
                };
            }
        }
        if self.remember == Remember::Ask
            && origin.sandbox.is_none()
            && self
                .saved
                .iter()
                .any(|saved| saved.path == origin.exe && Some(saved) == origin.image())
        {
            return Direct::Allow;
        }
        self.default
    }

    fn verdict(&self, origin: Option<&Origin>, grant: Grant) -> Verdict {
        let Some(origin) = origin else {
            return match self.default {
                Direct::Allow => Verdict::Allow,
                Direct::Ask => Verdict::Ask,
                Direct::Deny => Verdict::Deny,
            };
        };

        if origin.denied.load(Ordering::Relaxed) {
            return Verdict::Deny;
        }

        if origin.role == ClientRole::Screenshot {
            return Verdict::Allow;
        }

        match self.mode(origin) {
            Direct::Allow => Verdict::Allow,
            Direct::Deny => Verdict::Deny,
            Direct::Ask if origin.allowed_for_connection(grant) && origin.image().is_some() => {
                Verdict::Allow
            }
            Direct::Ask => Verdict::Ask,
        }
    }

    pub(crate) fn gate(&mut self, list: List) {
        self.gated.push(list);
    }

    pub(crate) fn ungate(&mut self, list: &List) {
        self.gated.retain(|held| held != list);
    }

    pub(crate) fn nothing_gated(&self) -> bool {
        self.gated.is_empty()
    }

    pub(crate) fn forget_dead_lists(&mut self) {
        self.gated.retain(List::is_alive);
    }

    /// Whether `list` may announce toplevels.
    pub(crate) fn lists(&self, list: &List) -> bool {
        self.gated.is_empty() || !self.gated.contains(list)
    }
}

impl State {
    /// What a direct client's new pixel capture session needs.
    pub(crate) fn admit(&self, client: &Client) -> Verdict {
        self.admit_for(client, Grant::Capture)
    }

    /// What a direct client's request for `grant` needs. Asking needs a portal that can show the dialog.
    pub(crate) fn admit_for(&self, client: &Client, grant: Grant) -> Verdict {
        match self.policy.verdict(client.get_data::<Origin>(), grant) {
            Verdict::Ask if self.ready_bind().is_none() => Verdict::Deny,
            verdict => verdict,
        }
    }

    /// Title of the toplevel a source names; `None` for the output or a window gone already.
    pub(crate) fn source_title(&self, source: Option<&Source>) -> Option<String> {
        let Some(Source::Toplevel {
            surface,
            generation,
        }) = source
        else {
            return None;
        };

        self.surfaces
            .iter()
            .find(|s| s.id == *surface && s.map_generation == *generation)
            .map(|s| s.title.clone())
    }

    /// Trace a direct session refused at creation; it never gets a capture session.
    pub(crate) fn refuse_direct(&mut self) {
        let id = self.capture.allocate_id();
        let reason = StopReason::Denied;

        self.trace
            .push(Event::Capture(CaptureEvent::Stop { id, reason }));
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
