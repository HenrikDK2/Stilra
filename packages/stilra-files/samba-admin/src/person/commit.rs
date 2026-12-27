use std::{fs, io::Write, path::Path};
use stilra_os_api::AtomicWrite;
use stilra_samba_admin::{Error, people::Person};

fn remove_userdb(dir: &Path, account: &str, uid: u32) {
    let _ = fs::remove_file(dir.join(format!("{uid}.user")));
    let _ = fs::remove_file(dir.join(format!("{account}.user")));
}

type AddSambaFn<'a> = &'a mut dyn FnMut(&str, &[u8]) -> Result<(), Error>;
type DeleteSambaFn<'a> = &'a mut dyn FnMut(&str);
type SavePeopleFn<'a> = &'a mut dyn FnMut(&[Person]) -> Result<(), Error>;
type PublishViewFn<'a> = &'a mut dyn FnMut() -> Result<(), Error>;

pub(super) struct AddOps<'a> {
    pub userdb: &'a Path,
    pub add_samba: AddSambaFn<'a>,
    pub delete_samba: DeleteSambaFn<'a>,
    pub save_people: SavePeopleFn<'a>,
    pub publish_view: PublishViewFn<'a>,
    pub out: &'a mut dyn Write,
}

/// Stage userdb -> Samba passdb -> people.json -> view -> pipe handover, rolling
/// back committed artifacts if any later step fails.
pub(super) fn commit_add(
    list: &mut Vec<Person>,
    person: Person,
    gid: u32,
    line: &[u8],
    ops: &mut AddOps<'_>,
) -> Result<(), Error> {
    let shell = "/run/current-system/sw/bin/nologin";
    let account_record = ops.userdb.join(format!("{}.user", person.account));
    let uid_link = ops.userdb.join(format!("{}.user", person.uid));

    AtomicWrite::new(account_record)
        .mode(0o644)
        .write(person.user_record(gid, shell).as_bytes())
        .map_err(|_| Error::Failed)?;
    let _ = fs::remove_file(&uid_link);
    if std::os::unix::fs::symlink(format!("{}.user", person.account), &uid_link).is_err() {
        remove_userdb(ops.userdb, &person.account, person.uid);
        return Err(Error::Failed);
    }

    if let Err(error) = (ops.add_samba)(&person.account, line) {
        (ops.delete_samba)(&person.account);
        remove_userdb(ops.userdb, &person.account, person.uid);
        return Err(error);
    }

    list.push(person.clone());
    if let Err(error) = (ops.save_people)(list) {
        list.pop();
        (ops.delete_samba)(&person.account);
        remove_userdb(ops.userdb, &person.account, person.uid);
        return Err(error);
    }

    if let Err(error) = (ops.publish_view)() {
        list.pop();
        if let Err(rollback) = (ops.save_people)(list) {
            eprintln!("stilra-samba-admin: rolling back people.json failed: {rollback:?}");
        }
        (ops.delete_samba)(&person.account);
        remove_userdb(ops.userdb, &person.account, person.uid);
        return Err(error);
    }

    let handover = writeln!(ops.out, "{}", person.account)
        .and_then(|()| ops.out.write_all(line))
        .map_err(|error| {
            eprintln!("stilra-samba-admin: handing over the password failed: {error}");
            Error::Failed
        });
    if let Err(error) = handover {
        list.pop();
        if let Err(rollback) = (ops.save_people)(list) {
            eprintln!("stilra-samba-admin: rolling back people.json failed: {rollback:?}");
        }
        if let Err(rollback) = (ops.publish_view)() {
            eprintln!("stilra-samba-admin: rolling back published view failed: {rollback:?}");
        }
        (ops.delete_samba)(&person.account);
        remove_userdb(ops.userdb, &person.account, person.uid);
        return Err(error);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use stilra_samba_admin::people::Permission;

    struct FailingWriter;
    impl Write for FailingWriter {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn sample_person() -> Person {
        Person {
            account: "anna-k3x".into(),
            name: "Anna".into(),
            owner: 1000,
            uid: 60100,
            disabled: false,
            pending: Some("/home/owner/Share".into()),
            permission: Permission::View,
        }
    }

    fn temp_userdb(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stilra-person-add-{tag}-{}-{}",
            std::process::id(),
            stilra_os_api::random::hex(6).unwrap()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rolls_back_userdb_when_samba_passdb_fails() {
        let dir = temp_userdb("passdb");
        let mut list = Vec::new();
        let mut deleted = Vec::new();
        let mut saved = false;
        let mut out = Vec::new();
        let mut add_samba = |_: &str, _: &[u8]| Err(Error::Failed);
        let mut delete_samba = |a: &str| deleted.push(a.to_owned());
        let mut save_people = |_: &[Person]| {
            saved = true;
            Ok(())
        };
        let mut publish_view = || Ok(());
        let mut ops = AddOps {
            userdb: &dir,
            add_samba: &mut add_samba,
            delete_samba: &mut delete_samba,
            save_people: &mut save_people,
            publish_view: &mut publish_view,
            out: &mut out,
        };

        let err = commit_add(&mut list, sample_person(), 999, b"pw\n", &mut ops);
        assert_eq!(err, Err(Error::Failed));
        assert!(list.is_empty());
        assert!(
            !saved,
            "people.json must not be saved before passdb succeeds"
        );
        assert_eq!(deleted, ["anna-k3x"]);
        assert!(!dir.join("anna-k3x.user").exists());
        assert!(!dir.join("60100.user").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rolls_back_everything_when_pipe_handover_fails() {
        let dir = temp_userdb("pipe");
        let mut list = Vec::new();
        let mut deleted = Vec::new();
        let mut saved_counts = Vec::new();
        let mut publish_calls = 0usize;
        let mut out = FailingWriter;
        let mut add_samba = |_: &str, _: &[u8]| Ok(());
        let mut delete_samba = |a: &str| deleted.push(a.to_owned());
        let mut save_people = |people: &[Person]| {
            saved_counts.push(people.len());
            Ok(())
        };
        let mut publish_view = || {
            publish_calls += 1;
            Ok(())
        };
        let mut ops = AddOps {
            userdb: &dir,
            add_samba: &mut add_samba,
            delete_samba: &mut delete_samba,
            save_people: &mut save_people,
            publish_view: &mut publish_view,
            out: &mut out,
        };

        let err = commit_add(&mut list, sample_person(), 999, b"pw\n", &mut ops);
        assert_eq!(err, Err(Error::Failed));
        assert!(list.is_empty());
        assert_eq!(saved_counts, [1, 0]);
        assert_eq!(publish_calls, 2);
        assert_eq!(deleted, ["anna-k3x"]);
        assert!(!dir.join("anna-k3x.user").exists());
        assert!(!dir.join("60100.user").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
