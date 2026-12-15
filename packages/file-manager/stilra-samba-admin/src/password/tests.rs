use super::*;

#[test]
fn helper_accepts_only_one_complete_utf8_line_and_confirms_it_twice() {
    for value in [" x λ ".to_string(), "a".repeat(MAX_BYTES)] {
        let line = format!("{value}\n");
        let mut reader = replacement(line.as_bytes()).unwrap();
        let mut actual = String::new();
        reader.read_to_string(&mut actual).unwrap();
        assert_eq!(actual, line.repeat(2));
    }
    for line in [
        &b""[..],
        b"\n",
        b"no terminator",
        b"a\nmore",
        b"a\nmore\n",
        b"a\r\n",
        b"a\0\n",
        b"\xff\n",
        format!("{}\n", "a".repeat(MAX_BYTES + 1)).as_bytes(),
    ] {
        assert!(matches!(replacement(line), Err(Error::Invalid)));
    }
    assert_eq!(run(1000, &["other".into()]), Err(Error::Invalid));
}

#[test]
fn local_backend_only_with_no_unix_password_sync_or_account_remapping() {
    let check = |name: &str, value: &str| {
        standalone(|key| {
            let default = match key {
                "security" => "USER",
                "server role" => "auto",
                "passdb backend" => "tdbsam",
                "domain logons" | "unix password sync" => "No",
                "username map" | "username map script" | "check password script" => "",
                _ => panic!("unexpected parameter"),
            };
            Ok(format!("{}\n", if name == key { value } else { default }))
        })
    };
    assert!(check("server role", "auto").is_ok());
    assert!(check("server role", "standalone server").is_ok());
    for (name, value) in [
        ("server role", "member server"),
        ("security", "ADS"),
        ("domain logons", "Yes"),
        ("passdb backend", "ldapsam"),
        ("passdb backend", "tdbsam:/alternate"),
        ("unix password sync", "Yes"),
        ("username map", "/etc/map"),
        ("username map script", "mapper"),
        ("check password script", "checker"),
    ] {
        assert_eq!(check(name, value), Err(Error::Unavailable));
    }
    assert_eq!(standalone(|_| Err(Error::Failed)), Err(Error::Failed));
}

#[test]
fn registration_and_update_require_unambiguous_name_and_uid() {
    let check = |rows| exists(rows, "alex", 1001);
    assert_eq!(check(""), Ok(false));
    assert_eq!(check("pat:1002:Pat\n"), Ok(false));
    assert_eq!(check("pat:1002:Pat\nalex:1001:\n"), Ok(true));
    for rows in [
        "Alex:1001:",
        "alex:1002:",
        "pat:1001:",
        "alex:1001:\nalex:1001:",
    ] {
        assert_eq!(check(rows), Err(Error::Denied));
    }
    for rows in ["malformed", ":1001:", "alex::", "alex:1001"] {
        assert_eq!(check(rows), Err(Error::Invalid));
    }
}

#[test]
fn reject_disabled_locked_and_non_user_accounts_and_nt_aliases() {
    let check = |unix: &str, nt: &str, flags: &str| {
        enabled(
            &format!(
                "Unix username:   {unix}\nNT username:    {nt}\nAccount Flags:     [{flags}]\nUser SID: ...\n"
            ),
            "alex",
        )
    };
    assert!(check("alex", "", "U         "));
    assert!(check("alex", "alex", "U     X   "));
    assert!(!check("pat", "alex", "U"));
    assert!(!check("alex", "other", "U"));
    for flags in ["", "D U", "U L", "U N", "W", "S", "X", "U?"] {
        assert!(!check("alex", "", flags));
    }
    assert!(!enabled("", "alex"));
}
