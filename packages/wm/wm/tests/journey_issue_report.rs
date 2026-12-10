//! The report key and `stilra report` each write one `stilra-report-YYYY-MM-DD-HH.MM.zip`
//! in HOME holding this session's deduplicated logs, system facts and the config, and
//! nothing that can carry a secret.

use std::{fs, path::PathBuf};
use stilra_journey::{Clock, Journey, Meta, Options};

const ISSUE_REPORT: Meta = Meta {
    name: "issue_report",
    risk: "the report key or `stilra report` writes no zip or one named differently from \
           stilra-report-YYYY-MM-DD-HH.MM.zip, leaves out the session's logs, system facts or \
           config, repeats identical log rows, includes an older session, per-app output or a \
           secret-bearing file",
    doc: "docs/behavior/behavior-diagnostics.md#issue-report",
    paths: &[
        "packages/wm/wm/src/profile/report",
        "packages/wm/wm/src/profile/issue.rs",
        "packages/wm/wm/src/ctl",
        "packages/wm/wm-profile-probe/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "the removed crash-report and log-bundle shell scripts (new \
               cases: neither script had one for the key or the CLI line)",
};

fn state_logs() -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_STATE_HOME").expect("case XDG_STATE_HOME"))
        .join("stilra/logs")
}

/// Member names and bodies of a stored zip, read from its central directory.
fn members(path: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let bytes = fs::read(path).expect("report zip");
    let end = bytes.len() - 22;
    let le16 = |at: usize| usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
    let le32 = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let mut at = le32(end + 16);
    let mut out = Vec::new();

    for _ in 0..le16(end + 10) {
        let (size, name_len, offset) = (le32(at + 24), le16(at + 28), le32(at + 42));
        let name = String::from_utf8(bytes[at + 46..at + 46 + name_len].to_vec()).unwrap();
        let data = offset + 30 + le16(offset + 26);
        out.push((name, bytes[data..data + size].to_vec()));
        at += 46 + name_len;
    }

    out
}

fn reports(journey: &Journey) -> Vec<PathBuf> {
    let mut found: Vec<_> = fs::read_dir(journey.home())
        .expect("home")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("stilra-report-") && name.ends_with(".zip"))
        })
        .collect();
    found.sort();

    found
}

fn check_name(path: &std::path::Path) {
    let name = path.file_name().unwrap().to_str().unwrap();
    let stamp = name
        .strip_prefix("stilra-report-")
        .unwrap()
        .trim_end_matches(".zip");
    let stamp = stamp.split("-").collect::<Vec<_>>();
    // YYYY-MM-DD-HH.MM, optionally -N for a second report in the same minute.
    assert!(stamp.len() == 4 || stamp.len() == 5, "{name}");
    assert_eq!(stamp[0].len(), 4, "{name}");
    assert!(
        stamp[3].len() == 5 && stamp[3].as_bytes()[2] == b'.',
        "{name}"
    );
}

fn check_content(path: &std::path::Path) {
    let members = members(path);
    let names: Vec<&str> = members.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"report.txt"), "{names:?}");
    assert!(names.contains(&"logs/stilra-session.log"), "{names:?}");
    assert!(names.contains(&"logs/wm.log"), "{names:?}");
    assert!(
        names.iter().all(|name| {
            *name == "report.txt" || name.starts_with("logs/") || name.starts_with("config/")
        }),
        "unexpected member: {names:?}"
    );
    assert!(
        names
            .iter()
            .all(|name| !name.contains("apps/") && !name.contains("token")),
        "{names:?}"
    );

    let body = |name: &str| {
        let (_, data) = members.iter().find(|(member, _)| member == name).unwrap();
        String::from_utf8_lossy(data).into_owned()
    };

    let wm = body("logs/wm.log");
    assert!(
        !wm.contains("msg=previous session"),
        "an older session is in the report"
    );
    let kept = wm
        .lines()
        .filter(|row| row.starts_with("wall=") && row.ends_with("msg=stalled"));
    assert_eq!(kept.count(), 1, "identical rows kept: {wm}");
    assert!(wm.contains("2 identical rows dropped"), "{wm}");

    let report = body("report.txt");

    for section in [
        "== system",
        "== compositor",
        "kernel:",
        "renderer:",
        "monitor:",
    ] {
        assert!(report.contains(section), "{section} missing from {report}");
    }

    let everything: String = members
        .iter()
        .map(|(_, data)| String::from_utf8_lossy(data).into_owned())
        .collect();

    for secret in ["hunter2", "sk-live-token", "clipboard-text"] {
        assert!(
            !everything.contains(secret),
            "{secret} leaked into the report"
        );
    }
}

#[test]
fn report_key_and_cli_line_write_the_same_zip() {
    stilra_journey::run(&ISSUE_REPORT, Options::default(), |journey| {
        let logs = state_logs();
        fs::create_dir_all(logs.join("apps")).unwrap();
        fs::write(
            logs.join("stilra-session.log"),
            "wall=1000 mono_ns=1 pid=1 level=Info component=stilra-session category=startup \
             msg=starting\n",
        )
        .unwrap();
        fs::write(
            logs.join("wm.log"),
            "wall=900 mono_ns=1 pid=2 level=Warn component=wm category=output \
             msg=previous session\n\
             wall=1001 mono_ns=2 pid=3 level=Warn component=wm category=frame msg=stalled\n\
             wall=1002 mono_ns=3 pid=3 level=Warn component=wm category=frame msg=stalled\n\
             wall=1003 mono_ns=4 pid=3 level=Warn component=wm category=frame msg=stalled\n",
        )
        .unwrap();
        fs::write(logs.join("apps/term.log"), "password: hunter2\n").unwrap();
        fs::write(logs.join("clipboard.log"), "clipboard-text sk-live-token\n").unwrap();
        // Rows carry `wall=` seconds; the journey clock is virtual, so the wall window opens
        // at the seeded session start and the files' mtime (now) is after it.

        assert!(reports(journey).is_empty());
        journey.key("Super+Shift+F11");
        let after_key = reports(journey);
        assert_eq!(after_key.len(), 1, "the report key wrote {after_key:?}");
        check_name(&after_key[0]);
        check_content(&after_key[0]);

        let path = journey.ctl("issue-report").expect("issue-report");
        let after_cli = reports(journey);
        assert_eq!(after_cli.len(), 2, "{after_cli:?}");
        assert_eq!(
            PathBuf::from(&path).parent(),
            Some(journey.home().as_path())
        );
        check_name(&PathBuf::from(&path));
        check_content(&PathBuf::from(path));
    });
}

stilra_journey::catalog!(ISSUE_REPORT);
