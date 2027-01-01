use crate::capture::indicator::ShareIndicator as _;
use crate::capture::share::ShareConfig as _;
use crate::handlers::selection::data_device::DataDeviceState as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::render::views::ViewsState as _;
use crate::session::idle::evaluate::IdleEvaluateState as _;
use crate::session::notice::SessionNoticeState as _;
use crate::state::arrange::ArrangeState as _;
use crate::state::window::WindowSurface as _;
pub(crate) mod notice;
use crate::handlers::system_bell::configure_bell_flash;
use crate::input::KeyRoute;
use crate::output::output_scale::set_named_hdr;
use crate::output::settings::reload_outputs;
use crate::state::State;
use std::io;
use std::path::Path;
use stilra_desktop::ExecutableSearch;
use wm_core::config::Config;
pub(crate) use wm_view_model::overlay;
pub(crate) use wm_view_model::style;

mod source;
pub(crate) mod startup;

pub(crate) use source::Loaded;
pub(crate) use source::RELOAD_TOKEN;
pub(crate) use source::Reload;
pub(crate) use source::check;
pub(crate) use source::read_config;

pub struct KmsReload<'a, 'b> {
    pub parts: Option<crate::backend::kms::hdr_switch::Parts<'a, 'b>>,
    pub options: &'a mut crate::backend::kms::Options,
}

pub fn apply_saved(
    reload: &mut Reload,
    state: &mut State,
    commands: &impl Fn(&Config, &mut ExecutableSearch) -> (String, String),
    starts: &mut crate::autostart::Autostart,
    xserver: Option<&mut crate::xwayland::Server>,
    kms: KmsReload<'_, '_>,
) -> io::Result<()> {
    let _tag = stilra_sys_profiling::heap_profile::Tag::new(
        stilra_sys_profiling::heap_profile::Subsystem::Config,
    );

    let Some((path, result)) = reload.ready(state.seat.binding()) else {
        return Ok(());
    };

    let path = Some(path.as_path());

    let (status, message) = match result {
        Ok(Loaded {
            config: mut c,
            keyboard,
            warnings: mut problems,
        }) => {
            // The keyboard keeps its layout; the rest of the config still applies.
            if let Err(error) = state.configure_keyboard_layouts(keyboard) {
                stilra_log::warn!("config", "keyboard layout: {error}");
                problems.push(format!("The keyboard layout did not change: {error}"));
            }

            let args = c.wallpaper.take();
            let wallpaper_off = c.wallpaper_off;
            let panel = c.panel;
            let notifications = c.notifications;
            let mut search = ExecutableSearch::default();
            let (term, launch) = commands(&c, &mut search);
            state
                .session
                .programs
                .configure_reload(&term, &launch, &c, &mut search);
            configure_bell_flash(state, c.bell_flash.unwrap_or_default());
            state.overlays.notice.configure(term, launch, path);
            state.diagnostics.capture.config_saved();

            // KMS re-plans `hdr`, peak, min and `hdr-metadata` before the color settings apply.
            if let Some(mut parts) = kms.parts {
                crate::backend::kms::hdr_switch::reload(&mut parts, kms.options, state, &c);
            }

            state.reload(c);
            problems.extend(state.displays.dark_outputs());
            state.show_errors(&problems)?;
            starts.configure(state)?;
            state.configure_wallpaper(args, wallpaper_off, path);
            state.configure_notifications(notifications, path);
            state.configure_panel(panel, path);
            ("ok", "config ok\n")
        }
        Err(errors) => {
            stilra_log::warn!("config", "{}", errors.join("\n"));
            state.show_errors(&errors)?;
            ("error", "config error\n")
        }
    };

    state.trace.push(crate::trace::Event::Config(status));
    stilra_log::info!(
        "config",
        result = status,
        path = path,
        "configuration reload finished"
    );
    // Child processes share stderr. Emit the complete record in one write.
    eprint!("{message}");

    if let Some(server) = xserver {
        server.rematch_classes();
    }

    Ok(())
}

impl State {
    /// Tearing, focus and idle policy, at startup and on reload.
    pub(crate) fn apply_policies(
        &mut self,
        disable_tearing: bool,
        click_to_focus: bool,
        idle: wm_core::config::Idle,
    ) {
        self.every_view(|state| state.direct.allow_tearing = !disable_tearing);
        self.seat.pointer_focus.follows_mouse = !click_to_focus;
        self.idle_configure(idle);
    }

    /// Window appearance and animation settings, at startup and on reload.
    pub(crate) fn apply_window_settings(
        &mut self,
        window: wm_core::config::Effects,
        outline: wm_core::config::Outline,
        animations: wm_core::config::Animations,
    ) {
        self.style.effects = window;
        self.style.outline = outline;
        self.render.anim.configure(animations);
    }

    /// App rules and screen sharing settings, at startup and on reload.
    pub(crate) fn apply_apps(
        &mut self,
        apps: Vec<wm_core::config::App>,
        screenshare: wm_core::config::Screenshare,
    ) {
        self.model.configure_tile_slots(&apps);
        self.consent.policy.configure(&screenshare, &apps);
        self.recheck_input_method();
        self.refresh_virtual_input(crate::input::ownership::Refresh::Policy);
        self.clipboard_cleanup(true);
        self.configure_share(screenshare.settings);
        self.style.apps = apps;
        self.capture.exclude.set_rules(screenshare.exclude);
    }

    pub fn reload(&mut self, mut config: wm_core::config::Config) {
        for (&pressed, route) in self.seat.pressed.iter().zip(&mut self.seat.routes) {
            if pressed && *route == KeyRoute::Focus {
                *route = KeyRoute::ReloadedFocus
            }
        }

        let first = self
            .outputs
            .first()
            .map_or("", |output| output.name.as_str());
        let fixture = self.hdr.per_output.is_some().then(|| first.to_owned());
        let color = |config: &_, base: Option<&_>| {
            crate::render::output_color::Settings::reloaded(config, fixture.as_deref(), base)
        };

        crate::xwayland::set_acceleration(config.xwayland_acceleration);
        reload_outputs(self, &config);
        self.model
            .replace_layouts(std::mem::take(&mut config.layouts));
        let first = color(&config, self.render.color_control.base());
        set_named_hdr(self, &config.named_outputs, config.hdr, &first);
        crate::render::output_color::reload(self, |base| color(&config, base));
        let inactive_changed = self.style.theme.outline_inactive != config.theme.outline_inactive;

        if inactive_changed
            || self.style.theme.desktop_background != config.theme.desktop_background
        {
            self.dirty = crate::render::Damage::full(self.w, self.h);
        }

        self.style.theme = config.theme;
        self.refresh_indicator_colors();
        self.apply_window_settings(config.window, (&self.style.theme).into(), config.animations);
        self.apply_apps(config.apps, config.screenshare);
        self.configure_indicator(config.focus_indicator);
        self.configure_input(
            config.input,
            config.workspace_swipe.unwrap_or(true),
            config.swipe_actions,
        );

        for surface in &mut self.surfaces {
            surface.material.settings = self
                .style
                .effects
                .resolve(&self.style.apps, surface.window());
            let shown = surface.decoration.border_color;
            let active_changed = surface.decoration.outline.active != self.style.outline.active;
            surface.set_outline(self.style.outline);

            // An unchanged reload draws nothing.
            if surface.decoration.border
                && (surface.decoration.border_color != shown || inactive_changed || active_changed)
                && let Some(r) = surface.rect
            {
                crate::render::outline::Outline::for_surface(surface, r)
                    .damage_color(&mut self.dirty);
            }
        }

        if self.seat.keys.pass != config.keys.pass {
            for surface in &mut self.surfaces {
                surface.window.pass_combos.clear();

                if let Some(id) = &surface.window.app_id {
                    surface.window.pass_combos.extend(
                        config
                            .keys
                            .pass
                            .iter()
                            .filter(|r| r.matches(id))
                            .map(|r| r.combo),
                    );
                    surface.window.pass_combos.sort_unstable();
                    surface.window.pass_combos.dedup();
                }
            }
        }

        self.apply_policies(config.disable_tearing, config.click_to_focus, config.idle);
        self.diagnostics.capture.configure(config.profile_auto_dump);
        self.diagnostics
            .capture
            .set_session_max(config.profile_session_max_mib);
        self.seat.keys = config.keys;

        if !self.seat.keys.pass.is_empty() {
            for k in &mut self.seat.keyboards {
                k.enable_routing()
            }
        }

        self.arrange();
    }

    pub fn show_errors(&mut self, errors: &[String]) -> io::Result<()> {
        if self.overlays.notice.previous.take().is_some() {
            self.overlays.notice.timer.set(0)?;
        }

        if let Some(old) = self.overlays.banner.take() {
            self.dirty.add(old.rect)
        }

        if !errors.is_empty() {
            let banner = crate::overlay::Banner::new(self.w, self.h, errors, &self.style.theme);
            self.dirty.add(banner.rect);
            self.overlays.banner = Some(banner);
        }

        Ok(())
    }
}

pub fn commands(
    config: &Config,
    terminal: &Option<String>,
    launcher: &Option<String>,
    search: Option<&mut ExecutableSearch>,
) -> (String, String) {
    (
        terminal
            .as_ref()
            .or(config.terminal.as_ref())
            .cloned()
            .unwrap_or_else(|| {
                search
                    .map_or_else(
                        stilra_desktop::default_terminal,
                        ExecutableSearch::default_terminal,
                    )
                    .into()
            }),
        launcher
            .as_ref()
            .or(config.launcher.as_ref())
            .cloned()
            .unwrap_or_else(default_launcher),
    )
}

fn default_launcher() -> String {
    const SEEK: &str = "stilra-seek";

    if std::env::var("STILRA_SEEK").as_deref() != Ok("off")
        && stilra_desktop::executable(SEEK).is_some()
    {
        SEEK.into()
    } else {
        String::new()
    }
}

/// Flows set `WM_TEST_COMPANIONS=off` so default-started companions stay away.
fn companions_off() -> bool {
    stilra_sys::test_var!("WM_TEST_COMPANIONS").is_some_and(|v| v == "off")
}

impl State {
    /// Starts the wallpaper with the block's arguments, or its defaults without a block,
    /// unless the config turns it off. `WM_TEST_COMPANIONS=off` changes only the default.
    pub fn configure_wallpaper(
        &mut self,
        args: Option<Vec<String>>,
        off: bool,
        path: Option<&Path>,
    ) {
        let tests_off = args.is_none() && companions_off();
        let args = (!off && !tests_off).then(|| args.unwrap_or_default());

        if let Err(e) = self.session.programs.wallpaper(args, path) {
            self.companion_error("Wallpaper", e);
        }
    }

    fn configure_notifications(&mut self, setting: Option<bool>, path: Option<&Path>) {
        let enabled = setting.unwrap_or(!companions_off())
            && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
        if let Err(error) = self.session.programs.notifications(enabled.then_some(path)) {
            stilra_log::warn!("app", "notification daemon failed: {error}");
        }
    }

    /// `WM_TEST_COMPANIONS=off` changes the default. An explicit setting still applies.
    pub fn configure_panel(&mut self, setting: Option<bool>, path: Option<&Path>) {
        let enabled = setting.unwrap_or(!companions_off());

        if let Err(e) = self.session.programs.panel(enabled.then_some(path)) {
            self.companion_error("Panel", e);
        }

        if let Err(e) = self.session.programs.lock_watch(!companions_off()) {
            stilra_log::warn!("config", "lock watcher failed: {e}");
        }
    }

    pub fn companion_error(&mut self, name: &str, error: io::Error) {
        self.show_notice(&format!(
            "{name} failed: {error}. Check {} settings in {}.",
            name.to_ascii_lowercase(),
            self.overlays.notice.path
        ));
    }
}
