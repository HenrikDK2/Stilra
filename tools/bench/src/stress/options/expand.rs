//! `--quick` and `--only NAME` as the plain flags they stand for.

use super::super::Result;
use super::Journey;

/// Name one stage or workload to run alone.
const ONLY: &str = "mixed, desktop, focus, panel, zerotier, notify, smoke, hdr, late-fence, shm-refused, idle-wake, scale2, churn, ux, contend-cpu, contend-io, contend-mem, scale-windows, scale-outputs, scale-hidpi or scale-hdr";

/// Rewrite `--quick` and `--only NAME` into the plain flags they stand for, in place, so later
/// flags still override them.
pub(super) fn expand(args: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let words: &[&str] = match flag.as_str() {
            // A short, light run to iterate on: under a minute, no probe sessions.
            "--quick" => &[
                "--windows",
                "16",
                "--workspaces",
                "2",
                "--no-perf",
                "--firefox",
                "0",
                "--files",
                "1",
                "--terminals",
                "2",
                "--rounds",
                "1",
                "--no-probes",
            ],
            "--only" => match rest.next().map(String::as_str) {
                Some("mixed") => &["--no-probes"],
                Some("desktop") => &["--desktop-only"],
                Some("focus") => &["--focus-only"],
                Some("panel") => &["--no-probes", "--no-services", "--panel-services"],
                Some("zerotier") => &["--no-probes", "--no-services", "--zerotier"],
                Some("notify") => &["--no-probes", "--no-services", "--notify-burst"],
                Some(name) if Journey::parse(name).is_some() => {
                    out.extend(["--journey".to_owned(), name.to_owned()]);
                    continue;
                }
                _ => return Err(format!("--only takes one of: {ONLY}")),
            },
            _ => {
                out.push(flag.clone());
                continue;
            }
        };
        out.extend(words.iter().map(|word| (*word).to_owned()));
    }
    Ok(out)
}
