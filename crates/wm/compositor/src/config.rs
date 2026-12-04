use crate::{input::KeyRoute, state::State};
use std::io;
use std::path::Path;
use wm_core::config::{Config, Diagnostic};

pub fn watch(path: Option<&Path>, enabled: bool) -> io::Result<Option<wm_sys::inotify::Watch>> {
    path.filter(|_| enabled)
        .map(wm_sys::inotify::Watch::new)
        .transpose()
}

pub fn startup(loaded: Result<Config, Vec<String>>, modifier: u32) -> (Config, Vec<String>) {
    match loaded {
        Ok(config) => (config, Vec::new()),
        Err(errors) => (
            Config::parse("", modifier).expect("built-in configuration"),
            errors,
        ),
    }
}

pub fn read_config(
    path: Option<&Path>,
    modifier: u32,
    required: bool,
) -> Result<Config, Vec<String>> {
    let source = if let Some(path) = path {
        match std::fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(source) => source,
                Err(err) => {
                    let bytes = err.as_bytes();
                    let lossy = String::from_utf8_lossy(bytes);
                    let mut errors = Config::parse(&lossy, modifier).err().unwrap_or_default();

                    for (i, line) in bytes.split(|&v| v == b'\n').enumerate() {
                        let mut column = 1;

                        for chunk in line.utf8_chunks() {
                            column += chunk.valid().chars().count();

                            if !chunk.invalid().is_empty() {
                                errors.push(Diagnostic::encoding(
                                    i + 1,
                                    column,
                                    &String::from_utf8_lossy(line),
                                ));
                                column += 1;
                            }
                        }
                    }

                    errors.sort_by_key(|d| (d.line, d.column));
                    return Err(errors
                        .iter()
                        .map(|d| d.format(&path.to_string_lossy()))
                        .collect());
                }
            },
            Err(e) if !required && e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(vec![format!("{}: {e}", path.display())]),
        }
    } else {
        String::new()
    };
    Config::parse(&source, modifier).map_err(|errors| {
        let file = path.unwrap_or(Path::new("config")).to_string_lossy();
        errors.iter().map(|d| d.format(&file)).collect()
    })
}

pub fn saved(
    watch: &mut wm_sys::inotify::Watch,
    path: Option<&Path>,
    s: &mut State,
    commands: &impl Fn(&Config) -> (String, String),
    starts: &mut crate::autostart::Autostart,
    name: &str,
) -> io::Result<()> {
    if watch.changed()? {
        let (status, message) = match read_config(path, s.binding_mod, true) {
            Ok(mut c) => {
                let args = c.wallpaper.take();
                let panel = c.panel;
                let (term, launch) = commands(&c);
                s.programs.configure(&term, &launch, name);
                s.notice.configure(term, launch, path);
                s.reload(c);
                s.show_errors(&[])?;
                starts.configure(s)?;
                s.configure_wallpaper(args);
                s.configure_panel(panel, path);
                ("ok", "config ok\n")
            }
            Err(errors) => {
                eprintln!("{}", errors.join("\n"));
                s.show_errors(&errors)?;
                ("error", "config error\n")
            }
        };

        s.trace.push(crate::trace::Event::Config(status));
        // Child processes share stderr. Emit the complete record in one write.
        eprint!("{message}");
    }

    Ok(())
}

impl State {
    pub(crate) fn release_reloaded_focus(&mut self, time: u32, key: u32) {
        use wayland_server::protocol::wl_keyboard::KeyState;
        self.serial = self.serial.wrapping_add(1);

        for k in &mut self.keyboards {
            let i = key as usize;
            let mask = 1u64 << (i % 64);
            let bits = &mut k.focused_presses[i / 64];

            if *bits & mask != 0 {
                k.object.key(self.serial, time, key, KeyState::Released);
                *bits &= !mask;
            }
        }
    }

    pub fn reload(&mut self, config: wm_core::config::Config) {
        for (&pressed, route) in self.pressed.iter().zip(&mut self.routes) {
            if pressed && *route == KeyRoute::Focus {
                *route = KeyRoute::ReloadedFocus
            }
        }

        crate::render::output_color::reload(
            self,
            (config.reference_white, config.peak_nits, config.min_nits),
        );
        self.model.replace_layouts(config.layouts);
        self.window = config.window;
        self.apps = config.apps;

        for surface in &mut self.surfaces {
            surface.settings = self.window.resolve(&self.apps, surface.app_id.as_deref());
        }

        if self.keys.pass != config.keys.pass {
            for surface in &mut self.surfaces {
                surface.pass_combos.clear();

                if let Some(id) = &surface.app_id {
                    surface.pass_combos.extend(
                        config
                            .keys
                            .pass
                            .iter()
                            .filter(|r| r.matches(id))
                            .map(|r| r.combo),
                    );
                    surface.pass_combos.sort_unstable();
                    surface.pass_combos.dedup();
                }
            }
        }

        self.allow_tearing = !config.disable_tearing;
        self.keys = config.keys;

        if !self.keys.pass.is_empty() {
            for k in &mut self.keyboards {
                k.enable_routing()
            }
        }

        self.arrange();
    }

    pub fn show_errors(&mut self, errors: &[String]) -> io::Result<()> {
        if self.notice.previous.take().is_some() {
            self.notice.timer.set(0)?;
        }

        if let Some(old) = self.banner.take() {
            self.dirty.add(old.rect)
        }

        if !errors.is_empty() {
            let banner = crate::overlay::Banner::new(self.w, self.h, errors);
            self.dirty.add(banner.rect);
            self.banner = Some(banner);
        }

        Ok(())
    }
}

pub fn commands(
    c: &Config,
    terminal: &Option<String>,
    launcher: &Option<String>,
) -> (String, String) {
    (
        terminal
            .as_ref()
            .or(c.terminal.as_ref())
            .cloned()
            .unwrap_or_else(|| "foot".into()),
        launcher
            .as_ref()
            .or(c.launcher.as_ref())
            .cloned()
            .unwrap_or_else(|| "lookapp".into()),
    )
}

pub struct Notice {
    pub duration_ns: u64,
    timer: wm_sys::event::Timer,
    programs: [String; 2],
    path: String,
    previous: Option<Option<crate::overlay::Banner>>,
}

impl Notice {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            duration_ns: 3_000_000_000,
            timer: wm_sys::event::Timer::new()?,
            programs: Default::default(),
            path: String::new(),
            previous: None,
        })
    }

    pub fn watch(
        &self,
        poll: &wm_sys::event::Poll,
        config: Option<&wm_sys::inotify::Watch>,
    ) -> io::Result<()> {
        use std::os::fd::AsFd;
        poll.watch(self.timer.as_fd(), 10)?;

        if let Some(w) = config {
            poll.watch(w.as_fd(), 8)?;
        }

        Ok(())
    }

    pub fn configure(&mut self, terminal: String, launcher: String, path: Option<&Path>) {
        self.programs = [launcher, terminal];
        self.path = path.map_or_else(
            || "$XDG_CONFIG_HOME/wm/config".into(),
            |p| p.display().to_string(),
        );
    }
}

impl State {
    pub fn launch_program(&mut self, terminal: bool) {
        match self.programs.launch(terminal) {
            Ok(pid) => self
                .trace
                .push(crate::trace::Event::Number("spawn", pid.into())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let setting = if terminal { "terminal" } else { "launcher" };
                let words =
                    wm_core::config::command_words(&self.notice.programs[usize::from(terminal)])
                        .unwrap_or_default();
                let program = words.first().map_or("", String::as_str);
                let message = format!(
                    "'{program}' was not found. Set {setting} = <program> in {}.",
                    self.notice.path
                );
                self.show_notice(&message);
            }
            Err(e) => eprintln!("launch: {e}"),
        }
    }

    pub fn configure_wallpaper(&mut self, args: Option<Vec<String>>) {
        if let Err(e) = self.programs.wallpaper(args) {
            self.companion_error("Wallpaper", e);
        }
    }

    pub fn configure_panel(&mut self, present: bool, path: Option<&Path>) {
        if let Err(e) = self.programs.panel(path.filter(|_| present)) {
            self.companion_error("Panel", e);
        }
    }

    pub fn companion_error(&mut self, name: &str, error: io::Error) {
        self.show_notice(&format!(
            "{name} failed: {error}. Check {} settings in {}.",
            name.to_ascii_lowercase(),
            self.notice.path
        ));
    }

    pub fn show_notice(&mut self, message: &str) {
        eprintln!("{message}");

        if let Err(e) = self.notice.timer.set(self.notice.duration_ns.max(1)) {
            eprintln!("shortcut notice timer: {e}");
            return;
        }

        let banner = crate::overlay::Banner::message(self.w, self.h, message);
        self.dirty.add(banner.rect);
        let old = self.banner.replace(banner);

        if let Some(b) = &old {
            self.dirty.add(b.rect);
        }

        self.notice.previous.get_or_insert(old);
    }

    pub fn expire_notice(&mut self) -> io::Result<()> {
        self.notice.timer.consume()?;

        if let Some(previous) = self.notice.previous.take() {
            if let Some(b) = self.banner.take() {
                self.dirty.add(b.rect);
            }

            if let Some(b) = &previous {
                self.dirty.add(b.rect);
            }

            self.banner = previous;
            eprintln!("shortcut notice expired");
        }

        Ok(())
    }
}
