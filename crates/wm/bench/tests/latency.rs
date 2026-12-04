use std::process::Command;

#[test]
fn directional_focus_report() {
    // Cargo builds workspace binaries alongside the integration test executables.
    let result = Command::new("python3")
        .args([
            "-c",
            r#"
import json, os, subprocess, sys, tempfile
from pathlib import Path
with tempfile.TemporaryDirectory() as state:
    path = Path(state) / "focus.json"
    proc = subprocess.run([sys.argv[1], "latency", "--scenario", "focus",
                           "--iterations", "4", "--output", path],
                          env=dict(os.environ, WM_BENCH_SIZE="160x120"), check=True,
                          stdout=subprocess.PIPE, text=True)
    data = json.loads(path.read_text())
    assert data["requested"] == data["attempted"] == 4
    assert not data["failures"] and not data["malformed_lines"]
    assert set(data["metrics_ns"]) == {"dispatch", "key_frame", "send_frame"}
    for name, row in data["metrics_ns"].items():
        assert name in proc.stdout and row["n"] == 4
        assert 0 <= row["min"] <= row["p50"] <= row["p95"] <= row["p99"] <= row["max"]
"#,
            env!("CARGO_BIN_EXE_wm-bench"),
        ])
        .status()
        .unwrap();
    assert!(result.success());
}
