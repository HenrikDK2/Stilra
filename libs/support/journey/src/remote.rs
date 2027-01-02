//! The compositor of an app case: wm's test fixture in a `journey-wm` process of its own,
//! driven over a control socket ([`stilra_wm_control::wire`]), so app test crates never
//! link the compositor and a compositor edit does not rebuild them.
//!
//! The host gets the socket as its stdin and the case environment (clock page included)
//! as its own; its stderr is the case's. Every call is one request and one reply in
//! order; a host that dies fails the waiting call with its exit status.

mod host;

pub(crate) use host::{VARIABLE as HOST, ensure as ensure_host};

use std::{
    cell::RefCell,
    fs::File,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{fs::FileExt, net::UnixStream},
    },
    process::{Child, Command, Stdio},
    time::Duration,
};
use stilra_sys::event::Signals;
use stilra_wm_control::{
    AnimationState, Codes, Compositor, Control, Frame, Input, LayerInfo, LockRecovery, Options,
    Sample, WindowInfo,
    wire::{self, Request, Wire},
};

/// A test client of the remote fixture (`wm_journey::testing::ClientId`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientId(pub usize);

/// A window a test client created (`wm_journey::testing::WindowId`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowId(pub usize);

/// wm's fixture in the `journey-wm` process.
pub struct Remote {
    link: Link,
    wakeups: OwnedFd,
    /// `journey-wm` writes each captured frame's pixels here, at offset 0.
    frames: File,
    /// The fixture's signal mask on this thread, as when it ran in process: the apps a
    /// case starts inherit it.
    _signals: Signals,
}

/// The control socket and the host process behind it.
struct Link {
    stream: UnixStream,
    child: RefCell<Child>,
}

impl Link {
    fn call<T: Wire>(&self, request: &Request) -> T {
        self.call_with_fds(request).0
    }

    fn call_with_fds<T: Wire>(&self, request: &Request) -> (T, Vec<OwnedFd>) {
        if let Err(error) = wire::send(&self.stream, request, &[]) {
            self.died(&format!("send {request:?}: {error}"));
        }

        let mut fds = Vec::new();

        match wire::receive(&self.stream, &mut fds) {
            Ok(Some(payload)) => match wire::decode(&payload) {
                Ok(value) => (value, fds),
                Err(error) => self.died(&format!("decode the reply to {request:?}: {error}")),
            },
            Ok(None) => self.died(&format!("closed the socket during {request:?}")),
            Err(error) => self.died(&format!("reply to {request:?}: {error}")),
        }
    }

    fn died(&self, what: &str) -> ! {
        let status = self.child.borrow_mut().try_wait().ok().flatten();
        panic!("journey-wm {what} (exit: {status:?}; its stderr is above)");
    }

    fn stream(&self, request: &Request) -> UnixStream {
        let ((), mut fds) = self.call_with_fds(request);
        assert_eq!(fds.len(), 1, "journey-wm sends one socket for {request:?}");

        UnixStream::from(fds.remove(0))
    }
}

/// The compositor's calls are inherent too, so a case reaches them without importing
/// [`Compositor`], as on the fixture.
impl Remote {
    fn call<T: Wire>(&self, request: &Request) -> T {
        self.link.call(request)
    }

    /// The `journey-wm` process id: the compositor's.
    pub fn pid(&self) -> u32 {
        self.link.child.borrow().id()
    }

    pub fn layers(&self) -> Vec<LayerInfo> {
        self.call(&Request::Layers)
    }

    pub fn connect_external(&mut self) -> UnixStream {
        self.link.stream(&Request::ConnectExternal)
    }

    pub fn connect_portal(&mut self) -> UnixStream {
        self.link.stream(&Request::ConnectPortal)
    }

    pub fn signals_hdr(&self) -> bool {
        self.call(&Request::SignalsHdr)
    }

    /// The codes come through the frame file, as little-endian `u16`s: the wire's
    /// per-value encoding cost ~0.2 s per capture.
    pub fn codes(&mut self) -> Codes {
        let ((width, height), maxval): ((usize, usize), u16) = self.call(&Request::Codes);
        let mut bytes = vec![0; width * height * 6];
        let read = self.frames.read_exact_at(&mut bytes, 0);
        read.expect("journey: read the codes");
        Codes::from_le_bytes(width, height, maxval, &bytes)
    }

    pub fn ctl(&mut self, line: &str) -> Result<String, String> {
        self.call(&Request::Ctl(line.to_owned()))
    }

    pub fn reload_config(&mut self) -> Vec<String> {
        self.call(&Request::ReloadConfig)
    }

    /// See `wm_journey::testing::Fixture::add_client`.
    pub fn add_client(&mut self) -> ClientId {
        ClientId(self.call::<u64>(&Request::AddClient) as usize)
    }

    /// See `wm_journey::testing::Fixture::client`: the client's calls go through the host.
    pub fn client(&mut self, id: ClientId) -> RemoteClient<'_> {
        RemoteClient { remote: self, id }
    }

    pub fn vulkan(&self) -> bool {
        self.call(&Request::Vulkan)
    }

    pub fn gpu_fallback(&self) -> bool {
        self.call(&Request::GpuFallback)
    }

    pub fn composed_on_gpu(&self) -> bool {
        self.call(&Request::ComposedOnGpu)
    }

    pub fn lose_device_on_next_submit(&mut self) {
        self.call::<()>(&Request::LoseDeviceOnNextSubmit);
    }

    pub fn device_loss_pending(&self) -> bool {
        self.call(&Request::DeviceLossPending)
    }

    /// See `wm_journey::testing::Fixture::login_reveal`.
    pub fn login_reveal(&mut self, content: bool) -> bool {
        self.call(&Request::LoginReveal(content))
    }
}

/// One remote test client, as `wm_journey::testing::Client`.
pub struct RemoteClient<'a> {
    remote: &'a mut Remote,
    id: ClientId,
}

impl RemoteClient<'_> {
    /// A toplevel of `app_id` filled with `color` (`0xRRGGBB`), mapped and committed.
    pub fn create_window(&mut self, app_id: &str, color: u32) -> WindowId {
        let request = Request::CreateWindow(self.id.0 as u64, app_id.to_owned(), color);

        WindowId(self.remote.call::<u64>(&request) as usize)
    }
}

impl Control for Remote {
    fn windows(&self) -> Vec<WindowInfo> {
        self.call(&Request::Windows)
    }

    fn focused(&self) -> Option<u32> {
        self.call(&Request::Focused)
    }

    fn workspace(&self) -> usize {
        self.call(&Request::Workspace)
    }

    fn animation(&self) -> AnimationState {
        self.call(&Request::Animation)
    }

    fn input(&mut self, input: Input) {
        self.call::<()>(&Request::Input(input));
    }

    /// The pixels come through the frame file: a socket costs ~8 ms per 4 MB frame.
    fn frame(&mut self) -> Frame {
        let (width, height): (usize, usize) = self.call(&Request::Frame);
        let mut bgra = vec![0; width * height * 4];
        self.frames
            .read_exact_at(&mut bgra, 0)
            .expect("journey: read the frame file");

        Frame {
            width,
            height,
            bgra,
        }
    }

    fn advance(&mut self, dt: Duration) {
        let nanos = u64::try_from(dt.as_nanos()).expect("a skip below 584 years");
        self.call::<()>(&Request::Advance(nanos));
    }
}

impl Compositor for Remote {
    fn boot(options: Options) -> Self {
        let exe = host::binary();
        let (ours, theirs) = UnixStream::pair().expect("journey-wm control socket");
        let mut command = Command::new(&exe);
        command.stdin(Stdio::from(OwnedFd::from(theirs)));
        let child = stilra_sys::inherit::spawn_bound(command)
            .unwrap_or_else(|error| panic!("journey: start {}: {error}", exe.display()));
        let link = Link {
            stream: ours,
            child: RefCell::new(child),
        };
        let ((), mut fds) = link.call_with_fds(&Request::Boot(options));
        assert_eq!(
            fds.len(),
            2,
            "journey-wm boots with its wakeups and frame file"
        );
        let frames = File::from(fds.remove(1));
        let deadline = Duration::from_secs(2);
        let signals = Signals::with_shutdown_deadline(deadline).expect("journey: block signals");

        Self {
            link,
            wakeups: fds.remove(0),
            frames,
            _signals: signals,
        }
    }

    fn layers(&self) -> Vec<LayerInfo> {
        Self::layers(self)
    }

    fn pid(&self) -> u32 {
        Self::pid(self)
    }

    fn wakeups(&self) -> BorrowedFd<'_> {
        self.wakeups.as_fd()
    }

    fn connect_external(&mut self) -> UnixStream {
        Self::connect_external(self)
    }

    fn connect_portal(&mut self) -> UnixStream {
        Self::connect_portal(self)
    }

    fn signals_hdr(&self) -> bool {
        Self::signals_hdr(self)
    }

    fn codes(&mut self) -> Codes {
        Self::codes(self)
    }

    fn ctl(&mut self, line: &str) -> Result<String, String> {
        Self::ctl(self, line)
    }

    fn reload_config(&mut self) -> Vec<String> {
        Self::reload_config(self)
    }

    fn set_lock_recovery(&mut self, recovery: LockRecovery) {
        self.call::<()>(&Request::SetLockRecovery(recovery));
    }

    fn start_profile(&self) {
        self.call::<()>(&Request::StartProfile);
    }

    fn stop_profile(&mut self) -> Vec<Sample> {
        self.call(&Request::StopProfile)
    }
}

impl Drop for Link {
    /// Closing the socket ends the host, which drops the fixture (its own children
    /// included) and exits; waiting keeps its output inside this case.
    fn drop(&mut self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
        let _ = self.child.get_mut().wait();
    }
}
