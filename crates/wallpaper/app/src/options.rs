use shared_image::Mode;
use std::path::PathBuf;

pub const USAGE: &str = "wallpaper [-o NAME|*] [-i FILE|DIR] [-m fill|fit|stretch|center|tile|solid] [-c #rrggbb] [--interval 30s|10m|1h] [--order random|sorted] [--transition none|fade|slide|wipe] [--duration 600ms]";
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    Fade,
    Slide,
    Wipe,
}

#[derive(Clone)]
pub struct Settings {
    pub path: Option<PathBuf>,
    pub mode: Mode,
    pub color: u32,
    pub interval: u64,
    pub sorted: bool,
    pub effect: Effect,
    pub duration: u64,
}

#[derive(Clone)]
enum Change {
    Path(PathBuf),
    Mode(Mode),
    Color(u32),
    Interval(u64),
    Sorted(bool),
    Effect(Effect),
    Duration(u64),
}

pub struct Options(Vec<(String, Change)>);
fn duration(s: &str) -> Result<u64, String> {
    for (unit, factor) in [
        ("ms", 1_000_000),
        ("s", 1_000_000_000),
        ("m", 60_000_000_000),
        ("h", 3_600_000_000_000),
    ] {
        if let Some(v) = s.strip_suffix(unit) {
            return v
                .parse::<u64>()
                .ok()
                .and_then(|n| n.checked_mul(factor))
                .ok_or_else(|| format!("invalid duration {s}"));
        }
    }
    Err(format!("duration needs ms, s, m or h: {s}"))
}

impl Options {
    pub fn parse() -> Result<Self, String> {
        let mut args = std::env::args_os().skip(1);
        let mut output = "*".to_string();
        let mut changes = Vec::new();
        while let Some(opt) = args.next() {
            let flag = opt.to_str().ok_or("invalid option")?;
            if flag == "--help" || flag == "-h" {
                println!("{USAGE}");
                std::process::exit(0);
            }
            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {flag}"))?;
            let change = if matches!(flag, "-i" | "--image") {
                Change::Path(value.into())
            } else {
                let s = value.to_str().ok_or("invalid option value")?;
                match flag {
                    "-o" | "--output" => {
                        output = s.into();
                        continue;
                    }
                    "-c" | "--color" if s.len() == 7 && s.starts_with('#') => Change::Color(
                        u32::from_str_radix(&s[1..], 16).map_err(|_| "invalid RGB color")?,
                    ),
                    "-m" | "--mode" => Change::Mode(match s {
                        "fill" => Mode::Fill,
                        "fit" => Mode::Fit,
                        "stretch" => Mode::Stretch,
                        "center" => Mode::Center,
                        "tile" => Mode::Tile,
                        "solid" | "solid_color" => Mode::Solid,
                        _ => return Err(format!("unknown mode {s}")),
                    }),
                    "--interval" => {
                        let t = duration(s)?;
                        if t == 0 {
                            return Err("interval must be positive".into());
                        }
                        Change::Interval(t)
                    }
                    "--duration" => Change::Duration(duration(s)?),
                    "--order" => Change::Sorted(match s {
                        "sorted" => true,
                        "random" => false,
                        _ => return Err(format!("unknown order {s}")),
                    }),
                    "--transition" => Change::Effect(match s {
                        "none" => Effect::None,
                        "fade" => Effect::Fade,
                        "slide" => Effect::Slide,
                        "wipe" => Effect::Wipe,
                        _ => return Err(format!("unknown transition {s}")),
                    }),
                    _ => return Err(format!("invalid option or value: {flag} {s}")),
                }
            };
            changes.push((output.clone(), change));
        }
        Ok(Self(changes))
    }

    pub fn settings(&self, name: &str) -> Settings {
        let mut s = Settings {
            path: None,
            mode: Mode::Fill,
            color: 0x1e1e2e,
            interval: 0,
            sorted: false,
            effect: Effect::Fade,
            duration: 600_000_000,
        };
        for (_, c) in self.0.iter().filter(|(o, _)| o == "*" || o == name) {
            match c {
                Change::Path(p) => s.path = Some(p.clone()),
                Change::Mode(m) => s.mode = *m,
                Change::Color(v) => s.color = *v,
                Change::Interval(v) => s.interval = *v,
                Change::Sorted(v) => s.sorted = *v,
                Change::Effect(v) => s.effect = *v,
                Change::Duration(v) => s.duration = *v,
            }
        }
        s
    }
}
