use crate::{Result, config, rail::widgets, session::desktop, status::services};

use stilra_app::{ClockReading, MinuteClock};
use stilra_desktop::AppGroups;
use stilra_ui::Text;

/// Default bookmarks: the first installed entry of each group.
const DEFAULT_GROUPS: [&[&str]; 3] = [
    // Terminal.
    &[
        "Alacritty",
        "alacritty",
        "foot",
        "kitty",
        "org.wezfurlong.wezterm",
        "wezterm",
    ],
    // Browser.
    &[
        "firefox",
        "chromium",
        "google-chrome",
        "brave-browser",
        "org.mozilla.firefox",
    ],
    // File manager.
    &[
        "files",
        "org.gnome.Nautilus",
        "thunar",
        "org.kde.dolphin",
        "pcmanfm",
        "nemo",
    ],
];

pub(crate) struct Content {
    pub(crate) services: services::Services,
    pub(crate) config: config::Config,
    pub(crate) clock: ClockReading,
    pub(crate) text: Text,
    pub(crate) icons: stilra_icons::Icons,
    /// Icons a new panel loaded before its first frame, until the other panels repaint them.
    pub(crate) preloaded_icons: Vec<(stilra_wlclient::OutputId, String)>,
    pub(crate) dock: AppGroups,
    pub(crate) measure: bool,
    profile: bool,
    pub(crate) report_icons_idle: bool,
}

impl Content {
    pub fn sample_memory(&self) {
        let icon_bytes = self.icons.retained_bytes();
        stilra_app::profiling::memory("memory:Icon cache", icon_bytes, 0, (0, 0));
        stilra_app::profiling::text(&self.text);
    }

    pub(crate) fn new(config: config::Config, timer: &MinuteClock) -> Result<Self> {
        let mut services = services::Services::new()?;
        services.set_tray(config.tray);
        services.set_mic_cue(config.mic_mute_sound == config::MicSound::On);

        Ok(Self {
            text: Text::new(&config.font, &config.mono),
            icons: stilra_icons::Icons::with_desktop(
                &config.icon_theme,
                stilra_desktop::icon_lookup(),
            ),
            preloaded_icons: Vec::new(),
            dock: AppGroups::default(),
            config,
            clock: timer.start(&services.system.clock)?,
            services,
            measure: stilra_sys::test_var!("WM_PANEL_MEASURE").is_some(),
            profile: stilra_sys::test_var!("WM_PANEL_PROFILE").is_some(),
            report_icons_idle: false,
        })
    }

    pub(crate) fn timed<T>(&mut self, stage: &str, operation: impl FnOnce(&mut Self) -> T) -> T {
        let start = self.profile.then(std::time::Instant::now);
        let result = operation(self);

        if let Some(start) = start {
            eprintln!("profile {stage} {}", start.elapsed().as_nanos());
        }

        result
    }

    /// What the switcher and the app section show for the current desktop.
    pub(crate) fn plan(&mut self, desktop: &desktop::Desktop) -> widgets::Plan {
        let numbers = desktop.visible_workspaces();
        let running = desktop.app_ids();

        let mut apps = match self.config.dock.as_deref() {
            Some(bookmarks) => self.dock.plan_with_images(bookmarks, &running, |id| {
                desktop
                    .window_icons
                    .process_for_app(id)
                    .and_then(|pid| self.icons.process_app_image(pid))
                    .or_else(|| desktop.launches.image_for_app(id))
            }),
            None => self.dock.plan_defaults(&DEFAULT_GROUPS, &running),
        };

        for key in desktop.launches.keys() {
            self.dock.include_launch(&mut apps, key);
        }

        widgets::Plan {
            numbers,
            apps,
            output: None,
        }
    }

    pub(crate) fn rail(
        &mut self,
        height: i32,
        desktop: &desktop::Desktop,
        output: stilra_wlclient::OutputId,
    ) -> widgets::Rail {
        let mut plan = self.plan(desktop);
        plan.output = Some(output);

        widgets::Rail::new(height, plan, desktop, &self.services)
    }

    /// Starts an empty icon cache when the configured theme changes.
    pub(crate) fn use_icon_theme(&mut self, theme: &str) {
        if theme != self.config.icon_theme {
            self.icons.set_theme(theme);
        }
    }

    #[inline]
    pub(crate) fn paint_context(&mut self) -> panel_dashboard_ui::PaintContext<'_, PanelIcons<'_>> {
        let indicators = crate::status::providers::Status::indicators(&self.services);
        panel_dashboard_ui::PaintContext {
            services: self.services.view(),
            indicators,
            theme: &self.config.theme,
            text: &mut self.text,
            icons: PanelIcons(&mut self.icons),
            clock: &self.clock,
            clock12: self.config.clock12,
        }
    }

    pub(crate) fn isolated_bench() -> Result<Self> {
        let services = services::Services::isolated_bench()?;
        let clock = MinuteClock::new()?.start(&services.system.clock)?;
        Ok(Self {
            services,
            clock,
            config: config::load(None),
            text: Text::hermetic(),
            icons: stilra_icons::Icons::new("hicolor"),
            preloaded_icons: Vec::new(),
            dock: AppGroups::default(),
            measure: false,
            profile: false,
            report_icons_idle: false,
        })
    }
}

pub(crate) struct PanelIcons<'a>(&'a mut stilra_icons::Icons);

impl panel_dashboard_ui::AppIconPainter for PanelIcons<'_> {
    #[inline]
    fn paint_app_icon(
        &mut self,
        painter: &mut stilra_ui::Painter,
        app: &str,
        area: stilra_ui::Rect,
        size: i32,
    ) {
        let _ = painter.app_icon(self.0, app, area, size);
    }
}

#[cfg(test)]
impl Content {
    pub(crate) fn isolated() -> Self {
        let services = services::Services::isolated();
        let clock = MinuteClock::new()
            .unwrap()
            .start(&services.system.clock)
            .unwrap();
        Self {
            services,
            clock,
            config: config::test_config(),
            text: Text::new("Inter", "monospace"),
            icons: Default::default(),
            preloaded_icons: vec![],
            dock: Default::default(),
            measure: false,
            profile: false,
            report_icons_idle: false,
        }
    }
}
