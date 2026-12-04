use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub fn path() -> Result<Option<PathBuf>, &'static str> {
    let mut args = env::args_os().skip(1);
    match args.next() {
        None => Ok(env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(p).join("wm/config"))),
        Some(flag) if flag == "--config" => {
            let path = args.next().ok_or("missing config file")?;
            if args.next().is_some() {
                return Err("unexpected argument");
            }
            Ok(Some(path.into()))
        }
        _ => Err("usage: panel [--config FILE]"),
    }
}

macro_rules! palette {
    ($( $name:ident = $key:literal, $dark:literal, $light:literal; )*)=>{
        #[derive(Clone,PartialEq)]
        pub struct Theme {$(pub $name:u32,)*}
        impl Theme{
            fn base(light:bool)->Self{Self{$($name:if light{$light}else{$dark},)*}}
            fn set(&mut self,key:&str,value:u32)->bool{
                match key{$($key=>self.$name=value,)* _=>return false}
                true
            }
        }
    }
}
// Unassociated RGBA, in the same order as the config notation.
palette! {
accent="accent",0xf5a524ff,0xe8930cff;
ink="accent-ink",0x1c1200ff,0x1c1200ff;
accent_text="accent-text",0xf7b54aff,0x965000ff;
soft="accent-soft",0xf5a52429,0xe8930c2e;
text1="text-1",0xeceef2ff,0x14161bff;
text2="text-2",0xb6bcc8ff,0x424856ff;
text3="text-3",0x8e95a3ff,0x5d6473ff;
glass="glass",0x14161cc7,0xfafafccc;
popover="popover",0x14161ceb,0xfcfcfdf0;
card="card",0xffffff0e,0xffffffa8;
hover="hover",0xffffff17,0x141e3214;
separator="separator",0xffffff17,0x141e321a;
border="border",0xffffff1f,0x141e321a;
highlight="highlight",0xffffff14,0xffffffb3;
shadow="shadow",0x00000073,0x1e283c2e;
focus="focus",0xf7b54aff,0x965000ff;
empty="ws-empty",0xffffff09,0x141e3209;
occupied="ws-occupied",0xffffff1c,0x141e321a;
active="ws-active",0xf5a524ff,0xe8930cff;
off="toggle-off",0xffffff0e,0x141e320f;
track="slider-track",0xffffff24,0x141e3221;
badge="badge",0xf5a524ff,0xe8930cff;
danger="danger",0xff6b5eff,0xff6b5eff;
success="success",0x4cc38aff,0x4cc38aff;
}
#[derive(PartialEq)]
pub struct Config {
    pub theme: Theme,
    pub dock: Vec<String>,
    pub font: String,
    pub mono: String,
    pub clock12: bool,
    pub iso: bool,
}
fn color(s: &str) -> Option<u32> {
    let s = s.strip_prefix('#')?;
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    match s.len() {
        6 => Some(n << 8 | 255),
        8 => Some(n),
        _ => None,
    }
}
pub fn load(path: Option<&Path>) -> Config {
    let source = path
        .and_then(|p| match fs::read_to_string(p) {
            Ok(s) => Some(s),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("panel: {}: {e}", p.display())
                }
                None
            }
        })
        .unwrap_or_default();
    let mut config = Config {
        theme: Theme::base(false),
        dock: "foot firefox nautilus editor chat music settings"
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        font: "Noto Sans".into(),
        mono: "Noto Sans Mono".into(),
        clock12: false,
        iso: true,
    };
    let mut blocks = Vec::new();
    let mut overrides = Vec::new();
    for (i, line) in source.lines().enumerate() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if let Some(name) = trimmed.strip_suffix('{') {
            blocks.push(name.trim());
            continue;
        }
        if trimmed == "}" {
            blocks.pop();
            continue;
        }
        if !matches!(blocks.as_slice(), ["panel"] | ["theme"]) || trimmed.is_empty() {
            continue;
        }
        let warn = || eprintln!("panel: line {}: invalid setting: {}", i + 1, line.trim());
        let Some((key, value)) = line.split_once('=') else {
            warn();
            continue;
        };
        let key = key.trim();
        if blocks == ["theme"] {
            let value = value.trim_start().strip_prefix('#').and_then(|v| {
                let tail = v.trim_end().split_once('#').map_or(v, |(v, _)| v);
                color(&format!("#{}", tail.trim_end()))
            });
            if let Some(n) = value {
                overrides.push((key, n, i + 1))
            } else {
                warn()
            }
            continue;
        }
        let v = value.split('#').next().unwrap_or("").trim();
        match (key, v) {
            ("theme", "dark" | "light") => config.theme = Theme::base(v == "light"),
            ("font", v) if !v.is_empty() => config.font = v.into(),
            ("mono", v) if !v.is_empty() => config.mono = v.into(),
            ("clock", "12h" | "24h") => config.clock12 = v == "12h",
            ("week", "iso" | "none") => config.iso = v == "iso",
            ("dock", v) => config.dock = v.split_whitespace().map(str::to_owned).collect(),
            _ => warn(),
        }
    }
    let explicit_active = overrides.iter().any(|(k, _, _)| *k == "ws-active");
    for (k, v, line) in overrides {
        if k == "accent" && !explicit_active {
            config.theme.active = v
        }
        if !config.theme.set(k, v) {
            eprintln!("panel: line {line}: unknown theme token {k}")
        }
    }
    config
}
