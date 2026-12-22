//! Shared fixture for the host launcher regression: a real Cargo workspace copy, the launcher
//! invocation with its Cargo call log, and stamp and identity helpers.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use stilra_tool_common::json::Json;
use stilra_tool_common::testing::TempDir;

pub use super::files::*;
pub type Env = BTreeMap<String, String>;

pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// One launcher invocation: its `key=value` stdout fields, the Cargo commands it triggered, output.
pub struct Launch {
    pub fields: HashMap<String, String>,
    pub commands: Vec<String>,
    pub out: Out,
}

impl Launch {
    pub fn field(&self, key: &str) -> &str {
        self.fields
            .get(key)
            .unwrap_or_else(|| panic!("missing field {key}: {}", self.out.stdout))
    }

    pub fn count(&self, command: &str) -> usize {
        self.commands.iter().filter(|seen| *seen == command).count()
    }

    pub fn clean(&self) -> bool {
        self.count("clean") > 0
    }
}

pub struct Fixture {
    pub source: PathBuf,
    pub base: PathBuf,
    pub root: PathBuf,
    pub outside: PathBuf,
    pub log: PathBuf,
    pub env: Env,
    pub real_cargo: String,
    _temp: TempDir,
}

pub struct Call<'a> {
    fixture: &'a Fixture,
    tool: String,
    extra: Env,
    args: Vec<String>,
    path: PathBuf,
    status: i32,
}

impl Call<'_> {
    pub fn env(mut self, key: &str, value: impl AsRef<OsStr>) -> Self {
        self.extra
            .insert(key.into(), value.as_ref().to_string_lossy().into_owned());
        self
    }

    pub fn envs(mut self, extra: &Env) -> Self {
        self.extra.extend(extra.clone());
        self
    }

    pub fn args(mut self, args: &[&str]) -> Self {
        self.args = args.iter().map(|a| a.to_string()).collect();
        self
    }

    pub fn at(mut self, path: &Path) -> Self {
        self.path = path.to_path_buf();
        self
    }

    pub fn status(mut self, status: i32) -> Self {
        self.status = status;
        self
    }

    pub fn run(self) -> Launch {
        let fixture = self.fixture;
        fs::write(&fixture.log, "").unwrap();
        // Builds go through the launcher itself: the `stilra-dev` wrapper runs an older build
        // instead of waiting for a compile. Only the executable override is the wrapper's.
        let wrapper = self
            .extra
            .contains_key(&format!("STILRA_{}_BIN", self.tool.to_uppercase()));
        let (program, args) = if wrapper {
            let program = self.path.join("tools/scripts/dev");
            (
                program.join(format!("stilra-{}", self.tool)),
                self.args.clone(),
            )
        } else {
            let mut args = vec![
                self.path.display().to_string(),
                format!("stilra-{}", self.tool),
            ];
            args.extend(self.args.clone());
            (self.path.join("tools/scripts/dev/lib/launcher"), args)
        };
        let env = merged(&fixture.env, &self.extra);
        let out = exec(&program, &args, &fixture.outside, &env);
        assert_eq!(
            out.code, self.status,
            "{} {}\n{}\n{}",
            self.tool, out.code, out.stdout, out.stderr
        );
        let fields = out
            .stdout
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let commands = read(&fixture.log).lines().map(str::to_owned).collect();
        Launch {
            fields,
            commands,
            out,
        }
    }
}

impl Fixture {
    /// A fresh workspace with nothing built.
    pub fn new() -> Self {
        let fixture = Self::empty();
        fixture.workspace();
        fixture
    }

    /// A fresh workspace after its first launch of `stilra-dev`.
    pub fn built() -> Self {
        let fixture = Self::new();
        fixture.dev();
        fixture
    }

    /// Use the compiler on `PATH` with its own sysroot, as a real checkout does.
    pub fn real_toolchain(&self) {
        fs::remove_file(self.base.join("bin/rustc")).unwrap();
    }

    fn empty() -> Self {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let temp = TempDir::new("stilra-launcher");
        let base = temp.path().to_path_buf();
        let (root, outside, proxy) = (
            base.join("repo with spaces"),
            base.join("outside"),
            base.join("bin"),
        );
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&proxy).unwrap();
        for name in ["cargo", "rustc"] {
            let script = format!("tools/launch/tests/fixtures/launcher-{name}.sh");
            std::os::unix::fs::symlink(source.join(script), proxy.join(name)).unwrap();
        }
        let path = std::env::var("PATH").unwrap();
        let [real_cargo, real_rustc] = ["cargo", "rustc"].map(|name| {
            which(name, &path).unwrap_or_else(|| panic!("the launcher regression needs {name}"))
        });
        let sysroot = base.join("sysroot");
        fs::create_dir_all(sysroot.join("lib/rustlib")).unwrap();
        fs::write(sysroot.join("lib/librustc_driver.so"), "driver").unwrap();
        fs::write(sysroot.join("lib/rustlib/components"), "rustc\n").unwrap();
        let mut env: Env = std::env::vars()
            .filter(|(k, _)| {
                !["CARGO_", "RUSTC", "RUSTFLAGS", "STILRA_"]
                    .iter()
                    .any(|p| k.starts_with(p))
            })
            .collect();
        if let Ok(home) = std::env::var("CARGO_HOME") {
            env.insert("CARGO_HOME".into(), home);
        }
        // Hosts whose default rustup toolchain is not the pin (cloud containers) select it as cloud-env does.
        let toolchain = std::env::var("RUSTUP_TOOLCHAIN")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                let pin = read(&source.join("nix/rust-toolchain.toml"));
                pin.split("channel = \"")
                    .nth(1)
                    .and_then(|r| r.split('"').next())
                    .unwrap()
                    .to_owned()
            });
        env.insert("RUSTUP_TOOLCHAIN".into(), toolchain);
        env.insert("PATH".into(), format!("{}:{path}", proxy.display()));
        env.insert("CARGO_NET_OFFLINE".into(), "true".into());
        env.insert(
            "LAUNCHER_TEST_LOG".into(),
            base.join("cargo.log").display().to_string(),
        );
        env.insert(
            "LAUNCHER_TEST_CARGO".into(),
            real_cargo.display().to_string(),
        );
        env.insert(
            "LAUNCHER_TEST_COMPILER".into(),
            real_rustc.display().to_string(),
        );
        env.insert(
            "LAUNCHER_TEST_SYSROOT".into(),
            sysroot.display().to_string(),
        );
        let log = base.join("cargo.log");
        let real_cargo = real_cargo.display().to_string();
        Self {
            source,
            base,
            root,
            outside,
            log,
            env,
            real_cargo,
            _temp: temp,
        }
    }

    pub fn call(&self, tool: &str) -> Call<'_> {
        Call {
            fixture: self,
            tool: tool.into(),
            extra: Env::new(),
            args: vec![],
            path: self.root.clone(),
            status: 0,
        }
    }

    pub fn dev(&self) -> Launch {
        self.call("dev").run()
    }

    pub fn stamp(&self, target: &Path) -> Json {
        stamp_of(target, "dev")
    }

    /// Run Cargo in `root` with `env`; panics unless it succeeds. Returns stdout.
    pub fn cargo(&self, root: &Path, env: &Env, args: &[&str]) -> String {
        let out = exec(&self.real_cargo, args, root, env);
        assert_eq!(out.code, 0, "cargo {args:?}: {}", out.stderr);
        out.stdout
    }

    /// Cargo's `compiler-artifact` messages for a JSON-format build.
    pub fn artifacts(&self, root: &Path, env: &Env, args: &[&str]) -> Vec<Json> {
        let stdout = self.cargo(root, env, args);
        let lines = stdout.lines().map(|l| Json::parse(l).unwrap());
        lines
            .filter(|m| m.get("reason").as_str() == Some("compiler-artifact"))
            .collect()
    }
}
