//! UPower battery and logind brightness fixtures.
use crate::wire::*;
use crate::{Service, log};
use std::path::PathBuf;
use stilra_dbus::{Connection, Kind, Message, Value};

const UPOWER: &str = "org.freedesktop.UPower";
const LOGIND: &str = "org.freedesktop.login1";
const SESSION: &str = "/session";
/// UPower `Type` of a battery and `State` of one that discharges.
const TYPE_BATTERY: u32 = 2;
const STATE_DISCHARGING: u32 = 2;
const WARNING_NONE: u32 = 1;
const WARNING_CRITICAL: u32 = 4;
const LOW_PERCENT: f64 = 15.0;

/// Battery at a fixed charge, discharging.
pub struct Battery {
    pub percent: f64,
}

impl Service for Battery {
    fn label(&self) -> &'static str {
        "power"
    }

    fn bus_name(&self) -> Option<&'static str> {
        Some(UPOWER)
    }

    fn system(&self) -> bool {
        true
    }

    fn handle(&mut self, bus: &mut Connection, msg: &Message) {
        if msg.kind != Kind::Call || msg.member.as_deref() != Some("GetAll") {
            return;
        }

        let warning = if self.percent < LOW_PERCENT {
            WARNING_CRITICAL
        } else {
            WARNING_NONE
        };
        let properties = props(vec![
            ("IsPresent", Value::Bool(true)),
            ("Type", Value::U32(TYPE_BATTERY)),
            ("Percentage", Value::Double(self.percent)),
            ("State", Value::U32(STATE_DISCHARGING)),
            ("WarningLevel", Value::U32(warning)),
            ("TimeToEmpty", Value::I64((self.percent * 60.0) as i64)),
        ]);

        bus.send(msg.reply(vec![properties])).unwrap();
    }
}

/// logind session that writes brightness requests into the fixture backlight directory.
pub struct Login {
    pub backlight: PathBuf,
}

impl Service for Login {
    fn label(&self) -> &'static str {
        "power"
    }

    fn bus_name(&self) -> Option<&'static str> {
        Some(LOGIND)
    }

    fn system(&self) -> bool {
        true
    }

    fn handle(&mut self, bus: &mut Connection, msg: &Message) {
        if msg.kind != Kind::Call {
            return;
        }

        let body = match (msg.member.as_deref(), msg.body.as_slice()) {
            (Some("GetSessionByPID"), _) => vec![path(SESSION)],
            (Some("SetBrightness"), [_, _, Value::U32(level)]) => {
                log("brightness", level);
                std::fs::write(&self.backlight, level.to_string()).unwrap();
                vec![]
            }
            _ => return,
        };

        bus.send(msg.reply(body)).unwrap();
    }
}
