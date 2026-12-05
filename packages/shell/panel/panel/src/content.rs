use crate::{
    Result,
    clock::{ClockReading, ClockSource},
    config, desktop, dock, services, widgets,
};

use stilra_sys::event::Timer;
use stilra_ui::Text;

pub(crate) struct Content {
    pub(crate) services: services::Services,
    pub(crate) config: config::Config,
    pub(crate) clock: ClockReading,
    pub(crate) text: Text,
    pub(crate) icons: stilra_icons::Icons,
    pub(crate) dock: dock::Dock,
    pub(crate) measure: bool,
    profile: bool,
    pub(crate) report_icons_idle: bool,
}

impl Content {
    pub(crate) fn new(config: config::Config, timer: &Timer) -> Result<Self> {
        let services = services::Services::new()?;

        Ok(Self {
            text: Text::new(&config.font, &config.mono),
            icons: stilra_icons::Icons::new(&config.icon_theme),
            dock: dock::Dock::new(),
            config,
            clock: services.system.clock.start(timer)?,
            services,
            measure: std::env::var_os("WM_PANEL_MEASURE").is_some(),
            profile: std::env::var_os("WM_PANEL_PROFILE").is_some(),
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
        widgets::Plan {
            numbers: desktop.visible_workspaces(),
            apps: self
                .dock
                .plan(self.config.dock.as_deref(), &desktop.app_ids()),
        }
    }

    pub(crate) fn rail(&mut self, height: i32, desktop: &desktop::Desktop) -> widgets::Rail {
        let plan = self.plan(desktop);

        widgets::Rail::new(height, plan, desktop, &self.services)
    }

    /// Starts an empty icon cache when the configured theme changes.
    pub(crate) fn use_icon_theme(&mut self, theme: &str) {
        if theme != self.config.icon_theme {
            self.icons = stilra_icons::Icons::new(theme);
        }
    }
}
