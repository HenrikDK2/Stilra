use super::{Costs, Value};

impl Costs {
    pub(super) fn startup(&mut self, event: &Value, phase: i64) {
        let now = crate::events::stamp(event);
        let path = match phase {
            1 => {
                self.socket_ns = Some(now);
                return;
            }
            2 => "socket to companion requests",
            3 => "socket to renderer",
            4 => "socket to initial frame",
            5 => "socket to session announcement",
            6 => "socket to autostart configuration",
            _ => return,
        };
        if let Some(start) = self.socket_ns
            && now >= start
        {
            self.add(event, "startup", path, "ns", now - start);
        }
    }

    pub(super) fn service(&mut self, name: &str, event: &Value) {
        let args = &event["args"];
        let code = args["arg0"].i();
        let other = args["arg1"].i();
        let panel = match name {
            "panel-event" => match code {
                1 => "workspace",
                2 => "window",
                3 => "urgency",
                4 => "done",
                5 => "notification hold",
                _ => "other",
            },
            "panel-sync" if code == 0 => "skipped sync",
            "panel-sync" => "desktop sync",
            "panel-sketch" if code == 0 => "no sketch",
            "panel-sketch" if other == 0 => "geometry or mode only",
            "panel-sketch" => "urgency changed",
            "rail-painted" if code == 1 => "full rail commit",
            "rail-painted" => "partial rail commit",
            "popup-painted" => "popup commit",
            "notification-event" | "notification-painted" => {
                let purpose = match (name, code) {
                    ("notification-event", 1) => "hold",
                    ("notification-event", _) => "ignored",
                    (_, 1) => "full commit",
                    _ => "timer commit",
                };
                self.add(event, "notifications", purpose, "events", 1);
                return;
            }
            "wallpaper-decode" => {
                self.wall(event, "wallpaper", "decode");
                self.add(event, "storage", "compressed wallpaper", "B", other);
                return;
            }
            "wallpaper-place" => {
                let mode = ["fill", "fit", "stretch", "center", "tile", "solid"]
                    .get(args["arg2"].i() as usize)
                    .unwrap_or(&"unknown");
                self.wall(event, "wallpaper", mode);
                self.add(event, "storage", "decoded wallpaper", "B", code);
                return;
            }
            "wallpaper-preload" => {
                let bytes = args["arg2"].i().saturating_add(args["arg3"].i());
                self.add(
                    event,
                    "storage",
                    "current + preloaded wallpaper",
                    "B",
                    bytes,
                );
                return;
            }
            _ => return,
        };
        self.add(event, "panel", panel, "events", 1);
    }
}
