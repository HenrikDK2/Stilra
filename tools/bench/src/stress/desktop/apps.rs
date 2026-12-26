use super::{Desktop, Duration, Instant, Path, Pipes, QUIET, Result, fs};
use crate::fixture_io::{finished_names, wait_new_name};
use std::io::BufRead;
use std::sync::mpsc;

impl Desktop<'_> {
    /// Starts `binary` and waits for its surface `role` (app id or layer namespace).
    fn launch(&mut self, binary: &str, role: &str, args: &[&str]) -> Result<()> {
        let start = Instant::now();
        self.session
            .spawn(&self.bin.join(binary), args, &[], QUIET)?;
        self.mapped(role, start)
    }

    fn file(&mut self, key: &str, folder: &Path, suffix: &str, header: &[u8]) -> Result<String> {
        let known = finished_names(folder, suffix);
        let start = Instant::now();
        self.send(key)?;
        let name = wait_new_name(folder, suffix, &known, Duration::from_secs(8))?;
        let path = folder.join(name);
        let content = fs::read(&path).map_err(|e| e.to_string())?;
        if !content.starts_with(header) {
            return Err(format!("{key}: invalid {suffix}"));
        }
        self.report.observed(
            key,
            &format!("{} byte {suffix} in private HOME", content.len()),
            start,
        )?;
        Ok(path.display().to_string())
    }

    pub(super) fn apps(&mut self) -> Result<()> {
        self.launch("stilra-wallpaper", "wallpaper", &["-m", "solid"])?;
        for (key, role) in [
            ("Super+Space", "stilra-seek"),
            ("Super+Escape", "osd-power"),
            ("Print", "screenshot"),
        ] {
            self.open(key, role)?;
            self.dismiss(role)?;
        }
        self.wait("screenshot client exit", |s| !s.screenshot)?;
        let picture = self.file(
            "Shift+Print",
            &self.session.join("pictures/Screenshots"),
            ".png",
            b"\x89PNG\r\n\x1a\n",
        )?;
        self.launch("stilra-image-viewer", "image-viewer", &[&picture])?;
        self.dismiss("image-viewer")?;
        Ok(())
    }

    pub(super) fn shell(&mut self) -> Result<()> {
        self.launch(
            "stilra-ssh-askpass",
            "stilra-ssh-askpass",
            &["Fixture prompt"],
        )?;
        self.dismiss("stilra-ssh-askpass")?;
        let rail = self
            .wait("panel rail", |s| s.panel_width > 0 && s.popup.is_none())?
            .panel_width;
        self.check("Super+N", "calendar popup mapped", |s| {
            s.popup.is_some() && s.panel_width == rail
        })?;
        self.send("Escape")?;
        self.wait("calendar dismissal", |s| s.popup.is_none())?;
        // Dashboard paints in the expanded panel layer, not a calendar popup.
        self.check("Super+S", "dashboard expanded the rail", |s| {
            s.panel_width > rail && s.popup.is_none()
        })?;
        self.send("Escape")?;
        self.wait("dashboard dismissal", |s| s.panel_width == rail)?;
        Ok(())
    }

    pub(super) fn indicators(&mut self) -> Result<()> {
        let path = self.session.join("pulse").display().to_string();
        let mut pulse = self.session.spawn(
            &self.bin.join("stilra-fakes"),
            &["pulse", &path, "--microphone", "--key-feedback"],
            &[],
            Pipes {
                stdout: true,
                ..QUIET
            },
        )?;
        pulse.wait_stdout("ready")?;
        let lines = pulse.stdout.take().ok_or("Pulse pipe")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in lines.lines().map_while(std::result::Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut login = None;
        for (key, role, event) in [
            ("XF86AudioRaiseVolume", "osd", "volume 36044"),
            ("XF86AudioLowerVolume", "osd", "volume 32768"),
            ("XF86AudioMute", "osd", "sink muted=1"),
            ("Super+M", "osd-microphone", "source mic muted=1"),
            ("XF86AudioMicMute", "osd-microphone", "source mic muted=0"),
            ("XF86MonBrightnessUp", "osd", "backlight fixture 55"),
            ("XF86MonBrightnessDown", "osd", "backlight fixture 50"),
        ] {
            if key == "XF86MonBrightnessUp" {
                self.bus("system")?;
                let mut peer = self.session.spawn(
                    &self.bin.join("stilra-fakes"),
                    &["stress-dialog", "brightness"],
                    &[],
                    Pipes {
                        stdout: true,
                        ..QUIET
                    },
                )?;
                peer.wait_stdout("ready")?;
                login = Some(peer);
            }
            let previous = self.snapshot()?.visible.get(role).copied();
            let start = Instant::now();
            self.send(key)?;
            let actual = if let Some(peer) = &mut login {
                peer.wait_stdout("")?.trim().to_owned()
            } else {
                rx.recv_timeout(Duration::from_secs(5))
                    .map_err(|e| format!("{key}: {e}"))?
            };
            if actual != event {
                self.report
                    .record(Err(format!("{key}: expected {event}, got {actual}")))?;
                continue;
            }
            if let Some(level) = actual.strip_prefix("backlight fixture ") {
                fs::write(self.devices.path().join("fixture/brightness"), level)
                    .map_err(|e| e.to_string())?;
            }
            let next = self.wait(key, |s| {
                s.visible.contains_key(role) && s.visible.get(role).copied() != previous
            })?;
            let (id, _) = next.visible[role];
            self.report.app(role, start, id, next.frame)?;
            self.report.observed(key, event, start)?;
        }
        Ok(())
    }

    pub(super) fn layout(&mut self) -> Result<()> {
        let group = self.snapshot()?.group;
        self.check("Super+Shift+Space", "keyboard group changed", |s| {
            s.group != group
        })?;
        Ok(())
    }

    fn bus(&mut self, kind: &str) -> Result<String> {
        let address = format!(
            "unix:path={}",
            self.session.join(&format!("{kind}-bus")).display()
        );
        let config = self.session.join(&format!("{kind}.conf"));
        fs::write(&config,format!(r#"<busconfig><type>{kind}</type><listen>{address}</listen><auth>EXTERNAL</auth>
            <policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>"#)).map_err(|e|e.to_string())?;
        let mut bus = self.session.spawn(
            Path::new("dbus-daemon"),
            &[
                "--nofork",
                "--print-address=1",
                &format!("--config-file={}", config.display()),
            ],
            &[],
            Pipes {
                stdout: true,
                ..QUIET
            },
        )?;
        bus.wait_stdout("unix:")?;
        Ok(address)
    }

    pub(super) fn notification(&mut self) -> Result<()> {
        let address = self.bus("session")?;
        let notice = self.toast(&address);
        self.report.record(notice)?;
        let dialogs = self.dialogs(&address);
        self.report.record(dialogs)?;
        self.portal(&address)
    }

    fn toast(&mut self, address: &str) -> Result<()> {
        let start = Instant::now();
        self.session
            .spawn(&self.bin.join("stilra-notify"), &[] as &[&str], &[], QUIET)?;
        crate::stress::dbus::wait_owner(address)?;
        crate::stress::dbus::notify(address, "Stress", "Private notification")?;
        self.mapped("notifications", start)
    }

    pub(super) fn share(&mut self) -> Result<()> {
        let mut capture = self.session.bench_tool(
            &["share-session"],
            Pipes {
                stdout: true,
                stdin: true,
                ..QUIET
            },
        )?;
        let pipe = capture.stdout.take().ok_or("missing share-session pipe")?;
        confirmed_copy(pipe, Duration::from_secs(8))?;
        self.wait("direct capture", |s| s.shares == 1 && !s.private)?;
        self.check("Super+Shift+P", "private mode enabled", |s| {
            s.private && s.shares == 1
        })?;
        self.check("Super+Shift+X", "direct capture stopped", |s| s.shares == 0)?;
        Ok(())
    }

    pub(super) fn artifacts(&mut self) -> Result<()> {
        let report = self.file(
            "Super+Shift+F11",
            &self.session.path.clone(),
            ".zip",
            b"PK\x03\x04",
        );
        self.report.record(report.map(drop))?;
        if self.snapshot()?.recording {
            return Err("isolated recorder already active".into());
        }
        self.check("Super+Shift+F12", "private recorder started", |s| {
            s.recording
        })?;
        Ok(())
    }
}

/// Match one complete marker. Closing the driver pipe on errors lets the
/// session supervisor shut down a stalled client, unblocking the reader.
fn confirmed_copy(mut pipe: impl std::io::Read + Send + 'static, limit: Duration) -> Result<()> {
    let (tx, rx) = mpsc::channel();

    std::thread::spawn(move || {
        let mut line = [0; 9];
        let result = pipe.read_exact(&mut line).map(|()| line);
        let _ = tx.send(result);
    });

    match rx.recv_timeout(limit) {
        Ok(Ok(line)) if &line == b"captured\n" => Ok(()),
        Ok(Ok(_)) => Err("unexpected share-session reply".into()),
        Ok(Err(error)) => Err(format!("missing capture confirmation: {error}")),
        Err(error) => Err(format!("waiting for capture confirmation: {error}")),
    }
}

#[test]
fn direct_capture_needs_a_complete_marker_before_the_deadline() {
    use std::os::unix::net::UnixStream;

    let limit = Duration::from_secs(2);
    confirmed_copy(&b"captured\n"[..], limit).unwrap();
    assert!(confirmed_copy(&b"uncaptured\n"[..], limit).is_err());
    assert!(confirmed_copy(&b"captured"[..], limit).is_err());
    assert!(confirmed_copy(std::io::empty(), limit).is_err());

    let (reader, _writer) = UnixStream::pair().unwrap();
    assert!(confirmed_copy(reader, Duration::ZERO).is_err());
}
