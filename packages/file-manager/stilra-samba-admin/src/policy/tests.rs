use super::*;
fn row() -> Export {
    Export {
        owner: "alex".into(),
        path: "/home/alex/Private".into(),
        name: "Shared".into(),
        readers: vec!["anna-k7f3".into()],
        writers: vec!["bob-x2q9".into()],
        available: stilra_samba_admin::Availability::Private,
    }
}
#[test]
fn opt_in_requires_the_exact_disabled_include_marker() {
    let text = format!(
        "[global]\n[stilra-managed-exports]\n-valid = no\ndirectory = /var/empty\ninclude = {FILE}\n[other]\npath=/srv/data\n"
    );
    assert!(has_marker(&text));
    for other in [
        text.replace("-valid = no", "-valid = yes"),
        text.replace(FILE, "/tmp/other"),
        text.replace("stilra-managed-exports", "global"),
        text.replace("[other]", "include = /tmp/other"),
    ] {
        assert!(!has_marker(&other));
    }
}
#[test]
fn static_exports_reserve_names_and_paths() {
    for data in [
        r#"[{"name":"SHARED","path":"/other"}]"#,
        r#"[{"name":"other","path":"/home/alex/Private"}]"#,
    ] {
        assert_eq!(
            declarations(data.as_bytes(), &[row()]),
            Err(Error::Conflict)
        );
    }
    assert_eq!(declarations(b"[]", &[row()]), Ok(()));
    assert_eq!(declarations(b"{}", &[row()]), Err(Error::Unavailable));
}
#[test]
fn samba_must_report_smb3_signing_encryption_and_other_restrictions() {
    let text = format!(
        "[global]\nregistry shares = No\ndomain logons = No\nusername map =\nusername map script =\n\
         server role = auto\nsecurity = USER\nserver min protocol = SMB3_11\nserver smb encrypt = required\n\
         server signing = required\nntlm auth = ntlmv2-only\nlanman auth = No\nrestrict anonymous = 2\n\
         map to guest = Never\ndisable netbios = Yes\nload printers = No\n\
         server multi channel support = No\nserver smb transports = 445\nsmb1 unix extensions = No\nsmb3 unix extensions = No\n\
         root postexec =\npreexec =\npostexec =\ninherit permissions = No\ninherit acls = No\n\
         admin users =\nforce group =\nread list =\nguest ok = No\nguest only = No\nwide links = No\n\
         printable = No\nread only = Yes\nbrowseable = Yes\n\
         [Shared]\npath = /home/alex/Private\navailable = Yes\nforce user = alex\n\
         valid users = anna-k7f3 bob-x2q9\nwrite list = bob-x2q9\nveto files = {VETO}\n\
         root preexec = {CHECK}\nroot preexec close = Yes\nbrowseable = No\nhide dot files = Yes\n\
         delete veto files = No\ncreate mask = 0600\nforce create mode = 0600\n\
         directory mask = 0700\nforce directory mode = 0700\nfollow symlinks = No\n"
    );
    assert_eq!(effective(&catalog(&text).unwrap(), &[row()]), Ok(()));
    for mismatch in [
        "guest ok = Yes",
        "valid users = bob-x2q9",
        "read only = No",
        "write list = anna-k7f3 bob-x2q9",
        "force group = staff",
        "force user = root",
        "follow symlinks = Yes",
        "directory mask = 0777",
        "root preexec =",
        "root preexec close = No",
    ] {
        let invalid = format!("{text}{mismatch}\n");
        assert_eq!(
            effective(&catalog(&invalid).unwrap(), &[row()]),
            Err(Error::Changed),
            "{mismatch}"
        );
    }
    for weak in [
        "ntlm auth = yes",
        "server min protocol = SMB2_10",
        "server min protocol = SMB2_02",
        "server smb encrypt = desired",
        "server smb encrypt = if_required",
        "server smb encrypt = off",
        "server signing = auto",
        "server signing = disabled",
        "map to guest = Bad User",
    ] {
        let (key, _) = weak.split_once(" = ").unwrap();
        let replaced: String = text
            .lines()
            .map(|line| if line.starts_with(key) { weak } else { line })
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            effective(&catalog(&replaced).unwrap(), &[row()]),
            Err(Error::Unavailable),
            "{weak}"
        );
    }
}
