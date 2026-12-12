use super::{Costs, Value};

const LOW: i64 = 0xffff_ffff;

impl Costs {
    pub(super) fn rows(&mut self, event: &Value) {
        let args = &event["args"];
        let width = args["arg0"].i() >> 32;
        let stride = args["arg0"].i() & LOW;
        let rows = args["arg1"].i() >> 32;
        let changed = args["arg1"].i() & LOW;
        let flags = args["arg2"].i();
        let backend = match flags & 255 {
            1 => "hash",
            2 => "scatter",
            3 => "sealed",
            4 => "kernel",
            5 => "damage copy",
            6 => "compare",
            _ => return,
        };
        let recent = if flags & 256 == 0 {
            "first since sweep"
        } else {
            "recent"
        };
        let pitch = if width == stride { "packed" } else { "pitched" };
        let path = format!("{backend} {pitch} {width}/{stride} B {recent}");
        self.add(event, "SHM", &path, "rows", rows);
        self.wall(event, "SHM wall", &path);
        if changed != 0 {
            self.add(event, "changed", &path, "rows", changed - 1);
            self.add(event, "compared", &path, "rows", rows);
        }
        let cpu = args["arg3"].i();
        if cpu > 0 {
            self.add(event, "SHM CPU", path, "ns", cpu - 1);
        }
    }

    pub(super) fn scaling(&mut self, event: &Value) {
        let args = &event["args"];
        let dimensions = args["arg1"].i();
        let crop = args["arg2"].i();
        let flags = args["arg3"].i() >> 48;
        let damage = args["arg3"].i() & ((1 << 48) - 1);
        let route = match flags & 15 {
            1 => "CPU",
            2 => "deferred",
            3 => "DMA-BUF GPU",
            4 => "CPU reader",
            _ => return,
        };
        let format = ["X8", "A8", "X10", "A10"][((flags >> 8) & 3) as usize];
        let size = |word: i64| format!("{}×{}", (word >> 16) & 65535, word & 65535);
        let path = format!(
            "{route} {format} {} crop {} → {} T{}",
            size(dimensions >> 32),
            size(crop),
            size(dimensions),
            (flags >> 4) & 15
        );
        self.wall(event, "scaling", &path);
        self.add(event, "scale damage", path, "px", damage);
    }

    pub(super) fn wall(&mut self, event: &Value, group: &'static str, path: &str) {
        if !event["dur"].is_null() {
            self.add(
                event,
                group,
                path,
                "ns",
                crate::py::round0(event["dur"].f() * 1000.),
            );
        }
    }
}
