//! UPower battery and logind brightness fixtures.
use crate::wire::*;
use crate::{Service, log};
use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use stilra_dbus::{Connection, Kind, Message, Value, testing::FixtureObjects};

const UPOWER: &str = "org.freedesktop.UPower";
const POWER_ROOT: &str = "/org/freedesktop/UPower";
const TEST: &str = "org.stilra.Fixture.Power";
const LOGIND: &str = "org.freedesktop.login1";
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE: &str = "org.freedesktop.UPower.Device";
const SESSION: &str = "/session";
/// UPower `Type` of a battery and `State` of one that discharges.
const TYPE_BATTERY: u32 = 2;
const STATE_DISCHARGING: u32 = 2;
const WARNING_NONE: u32 = 1;
const WARNING_CRITICAL: u32 = 4;
const LOW_PERCENT: f64 = 15.0;

fn warning(percent: f64) -> u32 {
    if percent < LOW_PERCENT {
        WARNING_CRITICAL
    } else {
        WARNING_NONE
    }
}

/// Battery initially discharging.
pub struct Battery(FixtureObjects);

impl Battery {
    pub fn new(percent: f64) -> Self {
        let mut objects = FixtureObjects::new("/");
        objects.insert(POWER_ROOT, UPOWER, [("OnBattery", Value::Bool(true))]);
        objects.insert(
            DISPLAY,
            DEVICE,
            [
                ("IsPresent", Value::Bool(true)),
                ("Type", Value::U32(TYPE_BATTERY)),
                ("Percentage", Value::Double(percent)),
                ("State", Value::U32(STATE_DISCHARGING)),
                ("WarningLevel", Value::U32(warning(percent))),
                ("TimeToEmpty", Value::I64((percent * 60.0) as i64)),
            ],
        );

        Self(objects)
    }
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
        if msg.interface.as_deref() == Some(TEST)
            && msg.member.as_deref() == Some("Update")
            && let [
                Value::Bool(on_battery),
                Value::U32(state),
                Value::Double(percent),
                Value::I64(empty),
                Value::I64(full),
            ] = msg.body.as_slice()
        {
            bus.send(
                self.0
                    .set(POWER_ROOT, UPOWER, "OnBattery", Value::Bool(*on_battery))
                    .unwrap(),
            )
            .unwrap();
            bus.send(
                self.0
                    .update(
                        DISPLAY,
                        DEVICE,
                        [
                            ("State", Value::U32(*state)),
                            ("Percentage", Value::Double(*percent)),
                            ("WarningLevel", Value::U32(warning(*percent))),
                            ("TimeToEmpty", Value::I64(*empty)),
                            ("TimeToFull", Value::I64(*full)),
                        ],
                    )
                    .unwrap(),
            )
            .unwrap();
            bus.send(msg.reply(vec![])).unwrap();
            return;
        }

        if let Some(reply) = self.0.reply(msg) {
            bus.send(reply).unwrap();

            if msg.member.as_deref() == Some("GetAll") {
                crate::bench_milestone("battery_snapshot");
            }
        }
    }
}

/// logind session that writes brightness requests into the fixture backlight directory.
pub struct Login {
    pub backlight: PathBuf,
    pub maximum: u32,
}

impl Login {
    pub fn value(&self, level: u32) -> String {
        assert!(level <= self.maximum, "brightness exceeds fixture maximum");
        let width = self.maximum.to_string().len().max(3);
        format!("{level:0width$}")
    }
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
                // Panel keeps the file open and can refresh while the next drag write runs.
                // Replace the fixed-width value in place so a read never sees a truncated file.
                OpenOptions::new()
                    .write(true)
                    .open(&self.backlight)
                    .unwrap()
                    .write_all_at(self.value(*level).as_bytes(), 0)
                    .unwrap();
                log("brightness", level);
                vec![]
            }
            _ => return,
        };

        bus.send(msg.reply(body)).unwrap();
    }
}

#[test]
fn charge_threshold_and_backlight_width() {
    assert_eq!(warning(14.), WARNING_CRITICAL);
    assert_eq!(warning(15.), WARNING_NONE);
    for (maximum, value) in [(3, "001"), (100, "001"), (4095, "0001")] {
        let login = Login {
            backlight: PathBuf::new(),
            maximum,
        };
        assert_eq!(login.value(1), value);
        assert_eq!(login.value(maximum).len(), value.len());
    }
}

#[cfg(test)]
mod tests;
