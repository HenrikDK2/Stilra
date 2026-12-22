//! Dialogs that normally require live desktop services. Only the private test peers
//! can ask, and the sole response is Escape. No credentials or real PAM helper.
use super::{Desktop, Instant, Pipes, QUIET, Result, Session, fs, scene};
use std::os::unix::fs::PermissionsExt;

/// The app `stilra-fakes stress-dialog` asks as.
const STRESS_APP: &str = "org.stilra.Stress";

impl Desktop<'_> {
    fn request(&mut self, kind: &str) -> Result<()> {
        let mut peer = self.session.spawn(
            &self.bin.join("stilra-fakes"),
            &["stress-dialog", kind],
            &[],
            Pipes {
                stdout: true,
                ..QUIET
            },
        )?;
        peer.wait_stdout("ready").map(drop)
    }

    pub(super) fn pickers(&mut self) -> Result<()> {
        for (mode, role) in [("single", "Files open"), ("save-file", "Files save")] {
            let start = Instant::now();
            let home = self.session.path.display().to_string();
            self.session.spawn(
                &self.bin.join("stilra-files"),
                &["--picker-v1", mode, &home, "", "0"],
                &[],
                QUIET,
            )?;
            let s = self.wait(role, |s| s.visible.contains_key("files"))?;
            self.report
                .app(role, start, s.visible["files"].0, s.frame)?;
            self.dismiss("files")?;
        }
        Ok(())
    }

    pub(super) fn dialogs(&mut self, address: &str) -> Result<()> {
        let helper = self.session.join("fixture-helper");
        fs::write(&helper,"#!/bin/sh\nread -r request\nprintf 'PAM_PROMPT_ECHO_OFF Fixture:\\n'\nread -r unused\nexit 1\n")
            .and_then(|()|fs::set_permissions(&helper,fs::Permissions::from_mode(0o700)))
            .map_err(|e|e.to_string())?;
        let env = [
            ("STILRA_POLKIT_HELPER".into(), helper.display().to_string()),
            ("DBUS_SYSTEM_BUS_ADDRESS".into(), address.to_owned()),
            ("STILRA_KEYRING_ANY_CALLER".into(), "1".into()),
        ];
        for (kind, args, role) in [
            ("polkit", &[] as &[&str], "stilra-polkit"),
            ("network", &["--network"], "stilra-network-secret"),
        ] {
            let start = Instant::now();
            self.request(kind)?;
            self.session
                .spawn(&self.bin.join("stilra-polkit"), args, &env, QUIET)?;
            self.mapped(role, start)?;
            self.dismiss(role)?;
        }
        // The network agent also owns the keyring prompter.
        let started = Instant::now();
        self.request("keyring")?;
        self.mapped("stilra-keyring-prompt", started)?;
        self.dismiss("stilra-keyring-prompt")
    }

    /// A state directory where the test app has one approved shortcut: the portal opens its
    /// shortcut editor only for an app that has any.
    fn remembered_shortcut(&self) -> Result<String> {
        let state = self.session.join("portal-state");
        fs::create_dir_all(state.join("stilra"))
            .and_then(|()| {
                fs::write(
                    state.join("stilra/share-shortcuts"),
                    format!("wm-share-shortcuts 1\n{STRESS_APP}\tstress\tCTRL+ALT+s\n"),
                )
            })
            .map_err(|e| e.to_string())?;
        Ok(state.display().to_string())
    }

    pub(super) fn portal(&mut self, address: &str) -> Result<()> {
        let mut start = Instant::now();
        self.request("picker")?;
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let state = self.remembered_shortcut()?;
        let mut portal = Session::start(
            self.bin,
            &["--size", "1280x800"],
            &[
                ("WM_TEST_STRESS", &scene::spec()?),
                ("PATH", &path),
                ("WM_PORTAL", "stilra-portal"),
                ("DBUS_SESSION_BUS_ADDRESS", address),
                ("XDG_STATE_HOME", &state),
            ],
            None,
        )?;
        let mut log = portal
            .wm_stderr
            .take()
            .ok_or("missing portal compositor log")?;
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut log, &mut std::io::stderr());
        });
        for (role, layer) in [
            ("Portal access", "wm-access"),
            ("Portal color picker", "wm-share"),
            ("Shortcut editor", "wm-share"),
        ] {
            if role == "Shortcut editor" {
                portal.spawn(
                    &self.bin.join("stilra"),
                    &["shortcuts", "manage", STRESS_APP],
                    &[],
                    QUIET,
                )?;
            }
            let shown = scene::wait(&portal, role, |s| s.visible.contains_key(layer))?;
            self.report
                .app(role, start, shown.visible[layer].0, shown.frame)?;
            start = Instant::now();
            portal.send(&["Escape"])?;
            scene::wait(&portal, "portal dismissal", |s| {
                !s.visible.contains_key(layer)
            })?;
        }
        Ok(())
    }
}
