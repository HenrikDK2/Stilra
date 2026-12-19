use std::collections::BTreeSet;

use super::{
    elf::{nix_store_root, parse_elf64_dynamic, read_elf_capped},
    maps::{maps_are_trusted, parse_dev, parse_map_line, trusted_mapped_file},
    *,
};

#[test]
fn an_unusable_process_descriptor_cannot_fall_back_to_a_recycled_pid() {
    // Older buses only supply numeric credentials. If ProcessFD is supplied,
    // a failed pidfd lookup must invalidate even an otherwise usable PID.
    let numeric = [
        ("ProcessID".into(), Value::U32(std::process::id())),
        (
            "UnixUserID".into(),
            Value::U32(stilra_sys::peercred::effective_uid()),
        ),
    ];
    let call = Message::bus("GetConnectionCredentials", vec![]);
    let mut reply = call.reply(vec![Value::dict_sv(numeric.clone())]);
    assert!(credentials(&reply).is_some());
    reply.body = vec![Value::dict_sv(
        numeric
            .into_iter()
            .chain([("ProcessFD".into(), Value::Fd(0))]),
    )];
    reply.fds.push(std::sync::Arc::new(
        fs::File::open("/dev/null").unwrap().into(),
    ));
    assert!(credentials(&reply).is_none());
}

#[test]
fn untrusted_ancestors_and_unprivileged_self_are_rejected() {
    // A shared sticky directory, whatever the runner's own /tmp is (a sandbox's is private).
    let shared = std::env::temp_dir().join(format!("stilra-ancestors-{}", std::process::id()));
    fs::create_dir_all(&shared).unwrap();
    fs::set_permissions(
        &shared,
        std::os::unix::fs::PermissionsExt::from_mode(0o1777),
    )
    .unwrap();
    let rejected = !trusted_ancestors(&shared.join("gcr-ssh-agent"));
    fs::remove_dir_all(&shared).unwrap();
    assert!(rejected);
    assert!(!trusted_ancestors(Path::new("gcr-ssh-agent")));
    assert!(trusted_program(std::process::id()).is_none());
}

#[test]
fn traced_or_malformed_status_is_rejected() {
    assert!(status_is_untraced(
        "Name:\tgcr-ssh-agent\nTracerPid:\t0\nUid:\t1000\n"
    ));
    assert!(!status_is_untraced(
        "Name:\tgcr-ssh-agent\nTracerPid:\t4242\n"
    ));
    assert!(!status_is_untraced("Name:\tgcr-ssh-agent\n"));
    assert!(!status_is_untraced("TracerPid:\tnotanumber\n"));
    assert!(!status_is_untraced("TracerPid:\t0\nTracerPid:\t0\n"));
    // Real /proc/self/status is readable and untraced in normal test execution.
    assert!(untraced(std::process::id()));
}

#[test]
fn ld_preload_and_ld_audit_in_environ_are_rejected() {
    assert!(environ_is_clean(b"HOME=/home/u\0PATH=/usr/bin\0"));
    assert!(!environ_is_clean(
        b"HOME=/home/u\0LD_PRELOAD=/nix/store/evil-so/libevil.so\0"
    ));
    assert!(!environ_is_clean(b"LD_AUDIT=/nix/store/evil.so\0"));
}

#[test]
fn untrusted_or_injected_executable_maps_are_rejected() {
    let valid_dev = parse_dev("08:01").unwrap();
    let valid_maps = "\
55a8f1234000-55a8f1250000 r-xp 00001000 08:01 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
7f8a12340000-7f8a12360000 r-xp 00000000 08:01 67890 /nix/store/def-glibc/lib/libc.so.6
7f8a12360000-7f8a12370000 rw-p 00000000 08:01 99999 /home/user/.local/share/keyrings/login.keyring
7fff123fa000-7fff123fc000 r-xp 00000000 00:00 0     [vdso]
ffffffffff600000-ffffffffff601000 --xp 00000000 00:00 0 [vsyscall]
";
    let closure: BTreeSet<PathBuf> = [
        PathBuf::from("/nix/store/abc-gcr"),
        PathBuf::from("/nix/store/def-glibc"),
    ]
    .into();
    let in_closure_and_dev = |path: &Path, dev: u64, _ino: u64| {
        dev == valid_dev && nix_store_root(path).is_some_and(|r| closure.contains(&r))
    };
    assert!(maps_are_trusted(valid_maps, in_closure_and_dev));

    // User-added /nix/store/zzz-evil.so (`nix store add-file`) is NOT in the exe's closure.
    let nix_store_preload = format!(
        "{valid_maps}7f8a12400000-7f8a12402000 r-xp 00000000 08:01 55555 /nix/store/zzz-evil.so\n"
    );
    assert!(!maps_are_trusted(&nix_store_preload, in_closure_and_dev));

    // Bind-mounted file on a different device (tmpfs `dev` != real `dev`) must be rejected.
    let wrong_dev = "\
55a8f1234000-55a8f1250000 r-xp 00001000 00:2a 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
";
    assert!(!maps_are_trusted(wrong_dev, in_closure_and_dev));

    // LD_PRELOAD from /tmp must be rejected.
    let preloaded =
        format!("{valid_maps}7f8a12400000-7f8a12402000 r-xp 00000000 08:01 55555 /tmp/evil.so\n");
    assert!(!maps_are_trusted(&preloaded, in_closure_and_dev));

    // Anonymous PROT_EXEC (shellcode) must be rejected.
    let anon_exec = format!("{valid_maps}7f8a12400000-7f8a12401000 r-xp 00000000 00:00 0 \n");
    assert!(!maps_are_trusted(&anon_exec, in_closure_and_dev));

    // Writable + executable mapping must be rejected.
    let rwx = "\
55a8f1234000-55a8f1250000 rwxp 00001000 08:01 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
";
    assert!(!maps_are_trusted(rwx, in_closure_and_dev));

    // memfd / deleted executable mapping must be rejected.
    let memfd = format!(
        "{valid_maps}7f8a12400000-7f8a12401000 r-xp 00000000 00:01 77777 /memfd:evil (deleted)\n"
    );
    assert!(!maps_are_trusted(&memfd, |_, _, _| true));

    // Empty or malformed maps must fail closed.
    assert!(!maps_are_trusted("", |_, _, _| true));
    assert!(!maps_are_trusted("malformed line\n", |_, _, _| true));
    assert!(!maps_are_trusted(
        "7fff123fa000-7fff123fc000 r-xp 00000000 00:00 0 [vdso]\n",
        |_, _, _| true
    ));
}

#[test]
fn real_proc_dev_encoding_mount_ns_and_elf_parser_work() {
    assert!(same_mount_namespace(std::process::id()));

    // Verify Linux makedev(major, minor) encoding for standard and extended devices.
    assert_eq!(parse_dev("00:17"), Some(23));
    assert_eq!(parse_dev("08:01"), Some(0x0801));
    assert_eq!(
        parse_dev("100:203"),
        Some(0x03 | (0x100 << 8) | (0x200 << 12))
    );
    assert_eq!(parse_dev("bad"), None);

    // Verify trusted_mapped_file accepts a real root-owned file with matching
    // dev+ino and rejects it when dev does not match.
    let self_maps = fs::read_to_string("/proc/self/maps").unwrap();
    let mut checked = false;
    for line in self_maps.lines() {
        if let Some((perms, _dev, _inode, path)) = parse_map_line(line)
            && perms.contains('x')
            && path.starts_with('/')
            && !path.starts_with("/nix/store/")
            && !path.ends_with(" (deleted)")
            && let Ok(meta) = fs::symlink_metadata(path)
            && meta.is_file()
            && meta.uid() == 0
            && meta.mode() & 0o022 == 0
            && trusted_ancestors_strict(Path::new(path))
        {
            assert!(trusted_mapped_file(
                Path::new(path),
                meta.dev(),
                meta.ino(),
                &BTreeSet::new()
            ));
            assert!(!trusted_mapped_file(
                Path::new(path),
                meta.dev().wrapping_add(1),
                meta.ino(),
                &BTreeSet::new()
            ));
            checked = true;
            break;
        }
    }
    assert!(
        checked,
        "expected at least one root-owned executable mapping in /proc/self/maps"
    );

    // Verify ELF64 parser reads our own test binary and rejects truncated/non-ELF bytes.
    let self_exe = fs::read_link("/proc/self/exe").unwrap();
    let elf_bytes = read_elf_capped(&self_exe).unwrap();
    let parsed = parse_elf64_dynamic(&elf_bytes, self_exe.parent().unwrap()).unwrap();
    assert!(parsed.interp.is_some());
    assert!(!parsed.needed.is_empty());
    assert!(parse_elf64_dynamic(b"not an elf", Path::new("/")).is_none());
    assert!(parse_elf64_dynamic(b"\x7fELF\x02\x01", Path::new("/")).is_none());
}

#[test]
fn ssh_agent_requires_its_own_systemd_user_service_cgroup() {
    assert!(cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/gcr-ssh-agent.service\n",
        1000
    ));
    assert!(cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/gcr-ssh-agent.service\n",
        1000
    ));
    // Interactive terminal / app scope must be rejected.
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-kitty-123.scope\n",
        1000
    ));
    // Delegated scope spoofing a child gcr-ssh-agent.service must be rejected.
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/podman.scope/gcr-ssh-agent.service\n",
        1000
    ));
    // Wrong UID cgroup must be rejected.
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1001.slice/user@1001.service/app.slice/gcr-ssh-agent.service\n",
        1000
    ));
    // Missing or duplicate unified cgroup entry must fail closed.
    assert!(!cgroup_is_ssh_agent("", 1000));
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/gcr-ssh-agent.service\n\
         0::/user.slice/user-1000.slice/user@1000.service/app.slice/gcr-ssh-agent.service\n",
        1000
    ));
}
