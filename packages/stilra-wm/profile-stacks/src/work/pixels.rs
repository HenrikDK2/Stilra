use super::{Costs, Value};

const LOW: i64 = 0xffff_ffff;

impl Costs {
    pub(super) fn rows(&mut self, event: &Value) {
        let args = &event["args"];
        let width = args["arg0"].i() >> 32;
        let stride = args["arg0"].i() & LOW;
        let rows = args["arg1"].i() >> 32;
        let changed = args["arg1"].i() & LOW;
        if width <= 0 || rows <= 0 || stride < width {
            return;
        }

        let flags = args["arg2"].i();
        let backend = match flags & 255 {
            1 => "hash",
            2 => "scatter",
            3 => "sealed",
            4 => "kernel",
            5 => "damage copy",
            6 => "compare",
            7 => "guarded",
            _ => return,
        };
        let recent = if flags & 256 == 0 {
            "first since sweep"
        } else {
            "recent"
        };
        self.transfers.rows(event, backend, width, stride, rows);
        let pitch = if width == stride { "packed" } else { "pitched" };
        let path = format!("{backend} {pitch} {width}/{stride} B {recent}");
        self.add(event, "SHM", &path, "rows", rows);
        self.wall(event, "SHM wall", &path);
        if (1..=rows + 1).contains(&changed) {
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
        if event["dur"].is_number() && event["dur"].f() >= 0. {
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

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn guarded_copy_costs_keep_kernel_fallback_and_residency_separate() {
    let mut costs = Costs::default();
    for flags in [4, 7, 7 | 256] {
        costs.observe(
            true,
            "shm-rows",
            &crate::obj! {"dur" => 1.5, "args" => crate::obj! {
                "arg0" => (12_i64 << 32) + 16, "arg1" => 8_i64 << 32,
                "arg2" => flags, "arg3" => 1001
            }},
        );
    }
    let report = costs.summary();
    let cpu = report["SHM CPU"].items();
    assert_eq!(cpu.len(), 3);
    for path in [
        "kernel pitched 12/16 B first since sweep",
        "guarded pitched 12/16 B first since sweep",
        "guarded pitched 12/16 B recent",
    ] {
        let row = cpu.iter().find(|row| row["path"].s() == path).unwrap();
        assert_eq!(row["count"].i(), 1);
        assert_eq!(row["total"].i(), 1000);
    }
}

#[test]
fn packed_hdr_transfer_and_invalid_rows() {
    let mut costs = Costs::default();
    for pass in 1..=4 {
        for source in [3, 259] {
            costs.observe(
            true,
            "hdr-pass",
            &crate::obj! {"args"=>crate::obj!{"arg0"=>pass,"arg1"=>12,"arg2"=>source,"arg3"=>2}},
        );
        }
    }

    for (stride, encoded) in [(7_i64, 1_i64), (8, 4)] {
        let args = crate::obj! {
            "arg0" => (8_i64 << 32) + stride,
            "arg1" => (2_i64 << 32) + encoded,
            "arg2" => 6,
        };
        costs.observe(true, "shm-rows", &crate::obj! { "args" => args });
    }

    let report = costs.summary();
    assert_eq!(report["HDR"].items().len(), 4);
    assert!(
        report["HDR"]
            .items()
            .iter()
            .all(|row| row["total"].i() == 24)
    );
    assert_eq!(report["HDR"][0]["total"].i(), 24);
    assert_eq!(report["SHM"].items().len(), 1);
    assert!(report["changed"].is_null());
    assert!(report["shm_requests"][0]["changed_rows"].is_null());
}
