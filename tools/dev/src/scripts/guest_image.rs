//! The initramfs of `agent-guest`: test executable, busybox, libraries and the init script.

use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const INIT: &str = r#"#!/bin/sh
export PATH=/bin
mount_fs() {
    busybox mount -t "$1" "$1" "$2" || busybox poweroff -f
}
mount_fs proc /proc
mount_fs sysfs /sys
mount_fs devtmpfs /dev
if [ -x /usr/bin/bsdtar ]; then
    export PATH=/usr/bin:/bin
    set -- /usr/bin/setpriv --reuid=1000 --regid=1000 --clear-groups
else
    set --
fi
"$@" /bin/unit-test "$(busybox cat /test-name)" --exact --nocapture
echo "TEST_EXIT=$?"
busybox poweroff -f
"#;

pub fn init_script() -> &'static str {
    INIT
}

fn text(error: impl ToString) -> String {
    error.to_string()
}

/// A private working directory, removed on every exit path.
pub struct TempWork(pub PathBuf);

impl TempWork {
    pub fn new() -> Result<Self> {
        for attempt in 0..1000u32 {
            let path =
                std::env::temp_dir().join(format!("agent-guest.{}.{attempt}", std::process::id()));

            if fs::DirBuilder::new().mode(0o700).create(&path).is_ok() {
                return Ok(Self(path));
            }
        }

        Err("agent-guest: cannot create a temporary directory".into())
    }
}

impl Drop for TempWork {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The test executable of the target named `package` (dashes as underscores), from Cargo's JSON
/// messages.
pub fn select_binary(messages: &str, package: &str) -> Result<String> {
    let name = package.replace('-', "_");
    let mut found = Vec::new();

    for line in messages.lines().filter(|line| !line.trim().is_empty()) {
        let entry = Json::parse(line)?;
        let matches = entry.get("reason").as_str() == Some("compiler-artifact")
            && entry.get("target").get("name").as_str() == Some(name.as_str())
            && entry.get("profile").get("test").as_bool() == Some(true);

        if let (true, Some(executable)) = (matches, entry.get("executable").as_str()) {
            found.push(executable.to_string());
        }
    }

    match found.as_slice() {
        [binary] => Ok(binary.clone()),
        _ => Err(format!(
            "agent-guest: expected one test executable for {package}, found {}",
            found.len()
        )),
    }
}

/// Builds `package`'s test target (`--lib`, or `--test NAME`) and returns the executable of the
/// target named `target`.
pub fn build_binary(work: &Path, package: &str, select: &[&str], target: &str) -> Result<String> {
    let output = Command::new("cargo")
        .args(["test", "--locked", "-p", package])
        .args(select)
        .args(["--no-run", "--message-format=json-render-diagnostics"])
        .stderr(Stdio::inherit())
        .output()
        .map_err(text)?;
    fs::write(work.join("build.json"), &output.stdout).map_err(text)?;

    if !output.status.success() {
        return Err(String::new());
    }

    select_binary(&String::from_utf8_lossy(&output.stdout), target)
}

/// Libraries `ldd` resolves for `binary`, copied below `guest` at their own paths.
pub fn copy_libraries(guest: &Path, binary: impl AsRef<Path>) -> Result<()> {
    let output = Command::new("ldd")
        .arg(binary.as_ref())
        .output()
        .map_err(text)?;

    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let words: Vec<&str> = line.split_whitespace().collect();

        if line.contains("=> not found") {
            return Err(format!(
                "Missing guest library: {}",
                words.first().unwrap_or(&"")
            ));
        }

        let source = match words.as_slice() {
            [_, "=>", path, ..] if path.starts_with('/') => *path,
            [path, ..] if path.starts_with('/') => *path,
            _ => continue,
        };
        let target = guest.join(source.trim_start_matches('/'));
        fs::create_dir_all(target.parent().ok_or("agent-guest: bad library path")?)
            .map_err(text)?;
        fs::copy(source, &target).map_err(text)?;
    }

    Ok(())
}

/// `chmod -R go-w,a+rX`.
fn open_modes(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(text)?;

    if meta.is_symlink() {
        return Ok(());
    }

    let mode = meta.permissions().mode();
    let exec = if meta.is_dir() || mode & 0o111 != 0 {
        0o111
    } else {
        0
    };
    fs::set_permissions(
        path,
        fs::Permissions::from_mode((mode & !0o022) | 0o444 | exec),
    )
    .map_err(text)?;

    if meta.is_dir() {
        for entry in fs::read_dir(path).map_err(text)?.flatten() {
            open_modes(&entry.path())?;
        }
    }

    Ok(())
}

fn list_tree(base: &Path, path: &Path, out: &mut Vec<u8>) {
    let relative = path.strip_prefix(base).unwrap_or(path);
    out.extend(
        format!("./{}", relative.display())
            .trim_end_matches('/')
            .as_bytes(),
    );
    out.push(0);

    if path.is_dir() && !path.is_symlink() {
        let mut entries: Vec<PathBuf> = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort_unstable();

        for entry in entries {
            list_tree(base, &entry, out);
        }
    }
}

pub struct Image {
    pub work: PathBuf,
    pub guest: PathBuf,
}

impl Image {
    pub fn new(work: &Path) -> Result<Self> {
        let guest = work.join("guest");

        for dir in ["bin", "dev", "sys", "proc", "tmp"] {
            fs::create_dir_all(guest.join(dir)).map_err(text)?;
        }

        Ok(Self {
            work: work.into(),
            guest,
        })
    }

    pub fn install_busybox(&self) -> Result<()> {
        fs::copy(
            self.work.join("local/usr/bin/busybox"),
            self.guest.join("bin/busybox"),
        )
        .map_err(text)?;
        std::os::unix::fs::symlink("busybox", self.guest.join("bin/sh")).map_err(text)
    }

    /// Keep the test unprivileged and install the real Debian helper in the guest. Its complete
    /// directory chain must pass `verified_tool` unchanged.
    pub fn install_zip_tools(&self, binary: &str) -> Result<()> {
        let bin = self.guest.join("usr/bin");
        fs::create_dir_all(&bin).map_err(text)?;
        fs::copy(self.work.join("local/usr/bin/bsdtar"), bin.join("bsdtar")).map_err(text)?;
        fs::copy("/usr/bin/setpriv", bin.join("setpriv")).map_err(text)?;
        copy_libraries(&self.guest, bin.join("bsdtar"))?;
        copy_libraries(&self.guest, bin.join("setpriv"))?;
        fs::copy(binary, self.guest.join("bin/unit-test")).map_err(text)?;
        open_modes(&self.guest)?;
        fs::set_permissions(self.guest.join("tmp"), fs::Permissions::from_mode(0o1777))
            .map_err(text)
    }

    /// Write init and the test name, then pack `guest.gz`.
    pub fn finish(&self, test: &str, init: &str) -> Result<()> {
        fs::write(self.guest.join("test-name"), format!("{test}\n")).map_err(text)?;
        fs::write(self.guest.join("init"), init).map_err(text)?;
        fs::set_permissions(self.guest.join("init"), fs::Permissions::from_mode(0o755))
            .map_err(text)?;
        let mut list = Vec::new();
        list_tree(&self.guest, &self.guest, &mut list);
        let mut cpio = Command::new(self.work.join("local/usr/bin/cpio"))
            .args(["--null", "-o", "-H", "newc", "--owner=0:0"])
            .current_dir(&self.guest)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(text)?;
        let mut input = cpio.stdin.take().ok_or("agent-guest: no cpio input")?;
        let archive = fs::File::create(self.work.join("guest.gz")).map_err(text)?;
        let mut gzip = Command::new("gzip")
            .arg("-1")
            .stdin(Stdio::from(
                cpio.stdout.take().ok_or("agent-guest: no cpio output")?,
            ))
            .stdout(archive)
            .spawn()
            .map_err(text)?;
        input.write_all(&list).map_err(text)?;
        drop(input);
        let packed = cpio.wait().map_err(text)?.success() & gzip.wait().map_err(text)?.success();

        if packed {
            Ok(())
        } else {
            Err("agent-guest: packing the guest failed".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_executable_is_the_one_lib_test_artifact() {
        let build = r#"{"reason":"compiler-artifact","target":{"name":"files_ops"},"executable":null,"profile":{"test":false}}
{"reason":"compiler-artifact","target":{"name":"files_ops"},"executable":"/t/files_ops-1","profile":{"test":true}}
{"reason":"compiler-artifact","target":{"name":"other"},"executable":"/t/other","profile":{"test":true}}
{"reason":"build-finished","success":true}"#;

        assert_eq!(select_binary(build, "files-ops").unwrap(), "/t/files_ops-1");
        assert!(select_binary(build, "wm").is_err());
    }

    #[test]
    fn modes_drop_group_and_world_write_and_open_reads() {
        let dir = std::env::temp_dir().join(format!("guest-modes-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/file"), "x").unwrap();
        fs::set_permissions(dir.join("sub/file"), fs::Permissions::from_mode(0o620)).unwrap();
        open_modes(&dir).unwrap();

        let mode = |name: &str| fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode("sub/file"), 0o644);
        assert_eq!(mode("sub") & 0o022, 0);
        let _ = fs::remove_dir_all(dir);
    }
}
