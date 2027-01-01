#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::export_rows;
use std::time::Duration;

fn export(text: &str) -> String {
    export_rows(text, &(Duration::ZERO..Duration::MAX))
}

#[test]
fn separate_hidden_values_processes_and_interrupted_runs() {
    let rows = "wall=1 mono_ns=1 pid=1 level=Info msg=private A\n\
                wall=2 mono_ns=2 pid=1 level=Info msg=private B\n\
                wall=3 mono_ns=3 pid=2 level=Info msg=private B\n\
                wall=4 mono_ns=4 pid=2 level=Info id=1 msg=first map\n\
                wall=5 mono_ns=5 pid=2 level=Info id=2 msg=first map\n\
                wall=6 mono_ns=6 pid=2 level=Info msg=private B\n\
                wall=7 mono_ns=7 pid=2 level=Info msg=private B\n";
    let out = export(rows);
    assert_eq!(out.matches("msg=*REDACTED*").count(), 4);
    assert_eq!(out.matches("msg=first map").count(), 2);
    assert!(out.ends_with("# 1 identical rows dropped\n"));
    assert!(!out.contains("private") && !out.contains(" id="));
}

#[test]
fn panel_events_keep_only_closed_names() {
    let rows = "wall=1 mono_ns=1 pid=1 level=Info component=panel category=startup config=private msg=panel configuration\n\
                wall=2 mono_ns=2 pid=2 level=Info component=wm category=surface role=\"layer\" namespace=\"panel\" msg=first commit\n\
                wall=3 mono_ns=3 pid=2 level=Info component=wm category=surface role=\"layer\" namespace=\"private\" msg=first map\n\
                wall=4 mono_ns=4 pid=2 level=Info component=wm category=surface msg=first map private\n";
    let out = export(rows);
    assert!(out.contains("msg=panel configuration"));
    assert!(out.contains("msg=panel first commit"));
    assert!(out.contains("msg=first map"));
    assert_eq!(out.matches("msg=*REDACTED*").count(), 1);
    assert!(!out.contains("private"));
}

#[test]
fn shm_fallback_requires_the_exact_template() {
    let row = "wall=1 mono_ns=1 pid=1 level=Info component=wm category=shm msg=shm import failed: step udmabuf-create errno 12 (640x480, 1228800 bytes): copies on the CPU";
    let out = export(row);
    assert!(out.ends_with("step=udmabuf-create msg=shm import failed\n"));
    assert!(!out.contains("640") && !out.contains("1228800"));
    for check in [
        "layout",
        "pool-kind",
        "shrink-seal",
        "write-seal",
        "pool-size",
    ] {
        let out = export(&row.replace("udmabuf-create errno 12", &format!("{check} errno 0")));
        assert!(
            out.ends_with(&format!("step={check} msg=shm import failed\n")),
            "{out}"
        );
    }
    for bad in [
        format!("{row} private"),
        row.replace("udmabuf-create", "private"),
        row.replace("errno 12", "errno private"),
        row.replace("640", "private"),
        row.replace("category=shm", "category=surface"),
    ] {
        assert!(export(&bad).ends_with("msg=*REDACTED*\n"));
    }
}

#[test]
fn changing_private_text_cannot_expand_past_the_file_budget() {
    use std::fmt::Write as _;
    let mut raw = String::new();
    for index in 0..100_000 {
        writeln!(raw, "wall=1 mono_ns=1 pid=1 msg=hidden{index}").unwrap();
    }
    raw.push_str("wall=2 mono_ns=1 pid=1 msg=stopping\n");
    let out = export(&raw);
    assert!(out.len() <= 4 << 20);
    assert!(out.starts_with("# Older rows omitted\nwall="));
    assert!(out.ends_with("msg=stopping\n"));
    assert!(!out.contains("hidden") && !out.contains("identical"));
}

#[test]
fn paired_shm_disconnects_keep_only_known_errors() {
    let protocol = "wall=1 mono_ns=1 pid=1 level=Warn component=wm category=protocol";
    let shm = "wall=1 mono_ns=2 pid=1 level=Warn component=wm category=shm";
    let client = "client=InnerClientId { id: 4, serial: 116 }";
    for message in [
        "unreadable shm buffer",
        "need a square shm buffer",
        "invalid pool size",
        "pool fd must be a local file or memfd",
        "too many or too large pools",
        "cannot map pool",
        "invalid pool resize",
        "pool exceeds the mapping cap",
        "cannot grow pool",
        "unsupported format",
        "invalid buffer bounds",
        "too many buffers",
    ] {
        let rows = format!(
            "{protocol} {client} interface=\"wl_surface\" object=28 code=0 msg={message}\n\
             {shm} {client} object=28 code=0 msg={message}\n"
        );
        assert_eq!(
            export(&rows),
            format!(
                "{protocol} client=*REDACTED* interface=\"wl_surface\" object=28 code=0 msg={message}\n\
                 {shm} client=*REDACTED* object=28 code=0 msg={message}\n"
            )
        );
    }

    for head in [protocol, shm] {
        for message in [
            "",
            "private",
            "unreadable shm buffer private",
            "private shm buffer",
        ] {
            let raw = format!("{head} client=private msg={message}\n");
            assert_eq!(
                export(&raw),
                format!("{head} fields=*REDACTED* msg=*REDACTED*\n")
            );
        }
    }
    for other in [
        protocol.replace("component=wm", "component=panel"),
        shm.replace("category=shm", "category=surface"),
    ] {
        let raw = format!("{other} msg=unsupported format\n");
        assert_eq!(export(&raw), format!("{other} msg=*REDACTED*\n"));
    }
}

#[test]
fn protocol_fields_require_the_exact_disconnect_shape() {
    let head = "wall=1 mono_ns=1 pid=1 level=Warn component=wm category=protocol";
    let client = "client=InnerClientId { id: 4, serial: 116 }";
    let row =
        format!("{head} {client} interface=\"wl_shm_pool\" object=1 code=4294967295 msg=private");
    let expected = format!(
        "{head} client=*REDACTED* interface=\"wl_shm_pool\" object=1 code=4294967295 msg=*REDACTED*\n"
    );
    assert_eq!(export(&row), expected);
    assert_eq!(
        export(&row.replace("wl_shm_pool", "private")),
        expected.replace("\"wl_shm_pool\"", "*REDACTED*")
    );
    for malformed in [
        row.replace("4294967295", "4294967296"),
        row.replace("object=1", "object=-1"),
        row.replace("object=1", "object=1 object=2"),
        row.replace("client=", "private="),
        row.replace("serial: 116", "serial: private"),
        row.replace("object=1", "title=\"private object=1\""),
    ] {
        assert_eq!(
            export(&malformed),
            format!("{head} fields=*REDACTED* msg=*REDACTED*\n")
        );
    }
}

#[test]
fn subsurface_role_error_requires_the_protocol_category() {
    let row = "wall=1 mono_ns=1 pid=1 level=Warn component=wm category=protocol \
               client=InnerClientId { id: 4, serial: 116 } interface=\"wl_subcompositor\" \
               object=46 code=0 msg=surface already has a role";
    assert_eq!(
        export(row),
        format!(
            "{}\n",
            row.replace("InnerClientId { id: 4, serial: 116 }", "*REDACTED*")
        )
    );
    for unknown in [
        format!("{row} private"),
        row.replace("category=protocol", "category=shm"),
    ] {
        assert!(export(&unknown).ends_with("msg=*REDACTED*\n"));
    }
}

#[test]
fn sign_in_outcomes_keep_their_message_and_lose_their_fields() {
    let head = "wall=1 mono_ns=1 pid=1 level=Warn component=wm category=kms";
    let kept = |message: &str| {
        export(&format!(
            "{head} output=1 waited_ms=500 map_after_commit_ms=Some(-20) msg={message}\n"
        ))
    };
    let redacted = format!("{head} fields=*REDACTED* msg=*REDACTED*\n");

    for message in [
        "login first frame with wallpaper",
        "login first frame on plain background",
        "login first frame black",
        "login plain background",
        "login wallpaper replaced plain background",
        "login wallpaper arrived during black fade",
        "login wallpaper still missing",
    ] {
        assert_eq!(
            kept(message),
            format!("{head} fields=*REDACTED* msg={message}\n")
        );

        for changed in [
            format!("{message} /home/alice"),
            format!("alice {message}"),
            message[..message.len() - 1].to_owned(),
        ] {
            assert_eq!(kept(&changed), redacted, "{changed}");
        }
    }

    for greeter in [
        "login handoff frame",
        "login exit hold started",
        "login exit hold ended",
    ] {
        assert_eq!(kept(greeter), redacted);
    }
}
