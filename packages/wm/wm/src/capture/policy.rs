//! Policy for clients that capture directly (ext-image-copy-capture, wlr-screencopy,
//! ext-foreign-toplevel-list): who may capture, who is asked, who is refused.
//!
//! Behavior: `docs/behavior/behavior-capture.md` `# Screen sharing`,
//! direct clients. A usability gate, not a
//! sandbox: the client is identified by its executable, which a same-user process can spoof.

use super::{CaptureEvent, Source, StopReason};
use crate::{handlers::share::consent::Pending, state::State, trace::Event};

use std::{
    fs,
    io::{self, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use wayland_protocols::ext::foreign_toplevel_list::v1::server as foreign;
use wayland_server::{
    Client, Resource,
    backend::{ClientData, ClientId, DisconnectReason},
};

use wm_core::config::{App, Direct, Remember, Screenshare};

/// A toplevel list global resource.
pub(crate) type ExtList = foreign::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1;

/// What a new direct capture request needs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allow,
    Ask,
    Deny,
}

/// Client data of every public client: its executable and what the user answered.
pub(crate) struct Origin {
    pub(crate) pid: Option<u32>,
    pub(crate) process_start_ticks: Option<u64>,
    /// `/proc/<pid>/exe` at connect time; empty when it cannot be read.
    pub(crate) exe: String,
    /// The list global is not advertised: `deny` applied when the client connected.
    list_hidden: bool,
    trusted: bool,
    panel: bool,
    /// Allowed until the client disconnects (consent answer `session`).
    allowed: AtomicBool,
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

        Self {
            pid,
            process_start_ticks: pid.and_then(crate::profile::surfaces::owner_start_ticks),
            list_hidden: invalid || policy.mode(&exe) == Direct::Deny,
            trusted: false,
            panel: false,
            exe,
            allowed: AtomicBool::new(false),
            denied: AtomicBool::new(invalid),
            gone: AtomicBool::new(false),
            sandbox: None,
        }
    }

    /// Only set on the public socket while the panel's child PID is held by wm.
    pub(crate) fn identify_panel(&mut self, pid: Option<u32>) {
        self.panel = pid.is_some() && self.pid == pid;
    }

    pub(crate) fn is_panel(&self, pid: Option<u32>) -> bool {
        self.panel && self.pid == pid && self.sandbox.is_none()
    }

    /// Only the socketpair inherited by the explicitly launched screenshot client.
    pub(crate) fn screenshot(stream: &UnixStream, policy: &Policy) -> Self {
        Self {
            list_hidden: false,
            trusted: true,
            ..Self::new(stream, policy)
        }
    }

    pub(crate) fn allow_for_connection(&self) {
        self.allowed.store(true, Ordering::Relaxed);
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
    /// `share-direct` app rules: executable basename and mode. Set by config reload.
    pub(crate) rules: Vec<(String, Direct)>,
    /// `panel-control = allow` app rules: executable basenames that may send panel requests.
    panel_control: Vec<String>,
    /// Executables answered `always`, from `$XDG_STATE_HOME/stilra/share-direct`.
    saved: Vec<String>,
    file: Option<PathBuf>,
    pub(crate) pending: Vec<Pending>,
    /// Lists that stay empty until their client is allowed.
    gated: Vec<ExtList>,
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
            .map(|text| saved_records(&text).map(String::from).collect())
            .unwrap_or_default();

        Self {
            default: fallback,
            fallback,
            remember: Remember::Ask,
            rules: Vec::new(),
            panel_control: Vec::new(),
            saved,
            file,
            pending: Vec::new(),
            gated: Vec::new(),
        }
    }

    /// Applies `screenshare.direct` and the apps' `share-direct` rules; startup and every reload.
    pub(crate) fn configure(&mut self, share: &Screenshare, apps: &[App]) {
        self.default = share.direct.unwrap_or(self.fallback);
        self.remember = share.settings.remember;

        self.rules = apps
            .iter()
            .filter_map(|app| Some((app.pattern.clone(), app.share_direct?)))
            .collect();

        self.panel_control = apps
            .iter()
            .filter(|app| app.panel_control)
            .map(|app| app.pattern.clone())
            .collect();
    }

    /// Whether `origin` may send panel requests: the launched panel, else an unsandboxed client
    /// whose connect-time executable basename has a `panel-control = allow` rule.
    pub(crate) fn panel_allowed(&self, origin: &Origin, panel_pid: Option<u32>) -> bool {
        if origin.is_panel(panel_pid) {
            return true;
        }

        let basename = origin.exe.rsplit('/').next().unwrap_or_default();

        origin.sandbox.is_none()
            && !basename.is_empty()
            && self.panel_control.iter().any(|name| name == basename)
    }

    /// Precedence: exe-basename rule, saved `always`, then `screenshare.direct`.
    fn mode(&self, exe: &str) -> Direct {
        let basename = exe.rsplit('/').next().unwrap_or(exe);

        if let Some((_, mode)) = self.rules.iter().find(|(name, _)| name == basename) {
            return *mode;
        }

        if self.remember == Remember::Ask
            && !exe.is_empty()
            && self.saved.iter().any(|saved| saved == exe)
        {
            return Direct::Allow;
        }

        self.default
    }

    fn verdict(&self, origin: Option<&Origin>) -> Verdict {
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

        if origin.trusted {
            return Verdict::Allow;
        }

        match self.mode(&origin.exe) {
            Direct::Allow => Verdict::Allow,
            Direct::Deny => Verdict::Deny,
            Direct::Ask if origin.allowed.load(Ordering::Relaxed) => Verdict::Allow,
            Direct::Ask => Verdict::Ask,
        }
    }

    /// Remember `exe` as always allowed; the answer still applies if the file cannot be written.
    pub(crate) fn save(&mut self, exe: &str) {
        if self.remember == Remember::Never
            || !recordable(exe)
            || self.saved.iter().any(|saved| saved == exe)
        {
            return;
        }

        self.saved.push(exe.to_owned());

        if let Some(path) = &self.file
            && let Err(error) = append_line(path, exe)
        {
            stilra_log::warn!("app", "share-direct save failed: {error}");
        }
    }

    pub(crate) fn gate(&mut self, list: ExtList) {
        self.gated.push(list);
    }

    pub(crate) fn ungate(&mut self, list: &ExtList) {
        self.gated.retain(|held| held != list);
    }

    pub(crate) fn forget_dead_lists(&mut self) {
        self.gated.retain(Resource::is_alive);
    }

    /// Whether `list` may announce toplevels.
    pub(crate) fn lists(&self, list: &ExtList) -> bool {
        self.gated.is_empty() || !self.gated.contains(list)
    }
}

/// `$XDG_STATE_HOME/stilra/share-direct`, else `$HOME/.local/state/stilra/share-direct`.
fn saved_file() -> Option<PathBuf> {
    let state = match std::env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        Some(state) => PathBuf::from(state),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
    };

    Some(state.join("stilra/share-direct"))
}

fn recordable(exe: &str) -> bool {
    exe.starts_with('/') && !exe.contains(['\n', '\r', '\0'])
}

fn saved_records(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
        .filter_map(|line| line.strip_suffix('\n'))
        .filter(|exe| recordable(exe))
}

fn append_line(path: &std::path::Path, exe: &str) -> io::Result<()> {
    let directory = path.parent().expect("state file has a parent");
    fs::create_dir_all(directory)?;
    let guard = fs::File::open(directory)?;
    guard.try_lock()?;

    let saved = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };

    stilra_os::AtomicWrite::private(path).write_with(|file| {
        for record in saved_records(&saved).filter(|record| *record != exe) {
            writeln!(file, "{record}")?;
        }

        writeln!(file, "{exe}")
    })
}

impl State {
    /// What a direct client's new session needs. Asking needs a portal that can show the dialog.
    pub(crate) fn admit(&self, client: &Client) -> Verdict {
        match self.policy.verdict(client.get_data::<Origin>()) {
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

#[cfg(test)]
mod tests;
