//! Folders that are never shared, with a reason Files can explain in one
//! line. The helper checks again as root after authorization.
use std::{fs, path::Path};

/// Names that hold keys or credentials. Also vetoed inside every share.
pub const PRIVATE: [&str; 9] = [
    ".ssh",
    ".gnupg",
    ".pki",
    "keyrings",
    ".password-store",
    ".netrc",
    ".git-credentials",
    ".aws",
    ".kube",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unsafe {
    /// The whole home folder.
    Home,
    /// Outside the owner's home folder.
    Outside,
    /// Inside a hidden folder such as `.config` or `.local`.
    Hidden,
    /// Inside or directly holding a folder or file named in [`PRIVATE`].
    PrivateKeys(&'static str),
}

impl Unsafe {
    /// Stable machine-readable reason: `home`, `outside`, `hidden` or
    /// `private:NAME`, for example `private:.ssh`.
    pub fn code(self) -> String {
        match self {
            Self::Home => "home".into(),
            Self::Outside => "outside".into(),
            Self::Hidden => "hidden".into(),
            Self::PrivateKeys(name) => format!("private:{name}"),
        }
    }
}

fn private(name: &std::ffi::OsStr) -> Option<&'static str> {
    PRIVATE.iter().copied().find(|p| name == *p)
}

/// The path itself, then its direct entries. Deeper entries are hidden and
/// refused by Samba's `veto files`, so the check stays one directory read.
pub fn check(path: &Path, home: &Path) -> Result<(), Unsafe> {
    location(path, home)?;
    entries(path)
}

fn location(path: &Path, home: &Path) -> Result<(), Unsafe> {
    if path == home {
        return Err(Unsafe::Home);
    }
    let relative = path.strip_prefix(home).map_err(|_| Unsafe::Outside)?;
    if relative.as_os_str().is_empty() || !home.starts_with("/home") {
        return Err(Unsafe::Outside);
    }
    for part in relative.iter() {
        if let Some(name) = private(part) {
            return Err(Unsafe::PrivateKeys(name));
        }
        if part.as_encoded_bytes().starts_with(b".") {
            return Err(Unsafe::Hidden);
        }
    }
    Ok(())
}

fn entries(path: &Path) -> Result<(), Unsafe> {
    for entry in fs::read_dir(path).map_err(|_| Unsafe::Outside)?.flatten() {
        if let Some(name) = private(&entry.file_name()) {
            return Err(Unsafe::PrivateKeys(name));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_os_files::file_tree::Stage;

    #[test]
    fn home_hidden_and_key_folders_are_refused_with_a_reason() {
        let home = Path::new("/home/alex");
        assert_eq!(check(home, home), Err(Unsafe::Home));
        assert_eq!(check(Path::new("/srv/data"), home), Err(Unsafe::Outside));
        assert_eq!(
            location(Path::new("/home/alex/.config/x"), home),
            Err(Unsafe::Hidden)
        );
        assert_eq!(
            location(Path::new("/home/alex/.ssh"), home).map_err(Unsafe::code),
            Err("private:.ssh".into())
        );
        assert_eq!(location(Path::new("/home/alex/Photos"), home), Ok(()));
        let stage = Stage::with_prefix(Path::new("/tmp"), ".samba-safety-").unwrap();
        assert_eq!(entries(stage.path()), Ok(()));
        fs::create_dir(stage.path().join(".gnupg")).unwrap();
        assert_eq!(entries(stage.path()), Err(Unsafe::PrivateKeys(".gnupg")));
    }
}
