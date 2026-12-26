//! Whether sharing really runs. The helper measures the units after every
//! change and at boot and keeps the result, with the last closed fault code,
//! in a root-only file; each owner's view carries it, so a listed share is
//! never shown as "Shared" while Samba or the guard is down.
use std::io;
use stilra_json::{Dict, Value};

pub const FILE: &str = "/var/lib/stilra-samba/runtime.json";

/// Why sharing is off. A closed list: nothing free-form reaches a view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    /// Shared folders could not be confirmed for their people.
    Activate,
    /// Samba or the guard did not start.
    Units,
    /// Samba or the guard stopped right after starting.
    Verify,
    /// The new settings were rejected and the old ones restored.
    Config,
    /// The list of shares could not be read at boot.
    Unreadable,
}

impl Fault {
    pub const ALL: [Self; 5] = [
        Self::Activate,
        Self::Units,
        Self::Verify,
        Self::Config,
        Self::Unreadable,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Activate => "activate",
            Self::Units => "units",
            Self::Verify => "verify",
            Self::Config => "config",
            Self::Unreadable => "unreadable",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.code() == code)
    }

    /// Shown after "Sharing is off:".
    pub fn reason(self) -> &'static str {
        match self {
            Self::Activate => "invited people couldn’t be confirmed",
            Self::Units => "Samba or the guard didn’t start",
            Self::Verify => "Samba or the guard stopped again",
            Self::Config => "Samba rejected the settings",
            Self::Unreadable => "the list of shares couldn’t be read",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Runtime {
    pub smbd: bool,
    pub guard: bool,
    pub fault: Option<Fault>,
}

impl Runtime {
    /// Why a share of this owner does not answer, if it does not.
    pub fn off(self, shared: bool) -> Option<&'static str> {
        if !shared {
            return None;
        }
        match self.fault {
            Some(fault) => Some(fault.reason()),
            None if !self.smbd || !self.guard => Some(Fault::Units.reason()),
            None => None,
        }
    }

    pub fn to_value(self, shared: bool) -> Value {
        let mut dict = Dict::new();
        dict.insert("shared", Value::Bool(shared));
        dict.insert("smbd", Value::Bool(self.smbd));
        dict.insert("guard", Value::Bool(self.guard));
        if let Some(fault) = self.fault {
            dict.insert("fault", Value::Str(fault.code().into()));
        }
        Value::Dict(dict)
    }

    /// `(shared, runtime)`; a missing entry (older view) is "not shared".
    pub fn from_value(value: &Value) -> Option<(bool, Self)> {
        let Value::Dict(_) = value else {
            return Some((false, Self::default()));
        };
        let flag = |key: &str| matches!(value.get(key), Value::Bool(true));
        let fault = match value.get("fault") {
            Value::Null => None,
            Value::Str(code) => Some(Fault::parse(code)?),
            _ => return None,
        };
        Some((
            flag("shared"),
            Self {
                smbd: flag("smbd"),
                guard: flag("guard"),
                fault,
            },
        ))
    }
}

/// Root only: the fault the helper last recorded. A missing file is none.
pub fn fault() -> Option<Fault> {
    let bytes = stilra_sys::fs::read_regular_limited(std::path::Path::new(FILE), 4096).ok()?;
    match stilra_json::parse(&bytes).ok()?.get("fault") {
        Value::Str(code) => Fault::parse(code),
        _ => None,
    }
}

/// Root only: record why sharing is off, or `None` once it runs.
pub fn record(fault: Option<Fault>) -> io::Result<()> {
    let mut dict = Dict::new();
    if let Some(fault) = fault {
        dict.insert("fault", Value::Str(fault.code().into()));
    }
    let text = stilra_json::dumps(&Value::Dict(dict), stilra_json::Style::Indent) + "\n";
    stilra_os_api::AtomicWrite::private(FILE).write(text.as_bytes())
}

/// Whether smbd runs now: its pid file names a live `smbd`.
pub fn smbd_running() -> bool {
    let pid = std::fs::read_to_string(SMBD_PID).unwrap_or_default();
    pid.trim().parse::<u32>().is_ok_and(|pid| {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "smbd")
    })
}

pub const SMBD_PID: &str = "/run/samba/smbd.pid";

/// Root only. The guard runs while it publishes its networks.
pub fn measure(guard: bool) -> Runtime {
    Runtime {
        smbd: smbd_running(),
        guard,
        fault: fault(),
    }
}
