//! Private headless compositor session for benchmarks (port of scripts/fixtures/flow_session.py).
//!
//! The session owns a scratch directory used as HOME and runtime dir, one `wm` process and the
//! client processes started through it; dropping it kills every process group and removes the
//! directory.

use crate::client::{Pipes, Proc, piped, wait_line};
use crate::common::Result;
use crate::env::base_env;
use crate::slot;
use std::ffi::OsStr;
use std::fs;
use std::io::BufReader;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdout, Command, Stdio};

pub struct Session {
    pub path: PathBuf,
    pub wm_pid: u32,
    bin: PathBuf,
    wm: PathBuf,
    env: Vec<(String, Option<String>)>,
    children: Vec<Child>,
    wm_stdout: Option<BufReader<ChildStdout>>,
    pub wm_stderr: Option<BufReader<ChildStderr>>,
}

impl Session {
    /// Start `wm` headless at `bin`/wm with `extra` arguments, `env` overrides and optional config.
    pub fn start(
        bin: &Path,
        extra: &[&str],
        env: &[(&str, &str)],
        config: Option<&str>,
    ) -> Result<Self> {
        let env: Vec<(&str, Option<&str>)> = env.iter().map(|(k, v)| (*k, Some(*v))).collect();

        Self::start_with(bin, &bin.join("wm"), extra, &env, config)
    }

    /// Like `start`; a `None` value unsets the variable.
    pub fn start_env(
        bin: &Path,
        extra: &[&str],
        env: &[(&str, Option<&str>)],
        config: Option<&str>,
    ) -> Result<Self> {
        Self::start_with(bin, &bin.join("wm"), extra, env, config)
    }

    /// Like `start_env`, with the compositor executable `wm` and helpers from `bin`.
    pub fn start_with(
        bin: &Path,
        wm: &Path,
        extra: &[&str],
        env: &[(&str, Option<&str>)],
        config: Option<&str>,
    ) -> Result<Self> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let path = std::env::temp_dir().join(format!(
            "wm-flow-{}-{}",
            std::process::id(),
            stamp.as_nanos()
        ));
        fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut vars = base_env(&path);
        vars.extend(
            env.iter()
                .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned))),
        );

        if let Some(text) = config {
            let file = path.join("config/stilra/config");
            fs::create_dir_all(file.parent().ok_or("config path")?).map_err(|e| e.to_string())?;
            fs::write(&file, text).map_err(|e| e.to_string())?;
        }

        let mut session = Session {
            path: path.clone(),
            wm_pid: 0,
            bin: bin.to_owned(),
            wm: wm.to_owned(),
            env: vars,
            children: Vec::new(),
            wm_stdout: None,
            wm_stderr: None,
        };

        let plain: Vec<(&str, &str)> = env.iter().filter_map(|(k, v)| Some((*k, (*v)?))).collect();
        session.spawn_wm(extra, &plain)?;

        Ok(session)
    }

    fn lookup(&self, name: &str) -> Option<&str> {
        self.env
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.as_deref())
    }

    fn spawn_wm(&mut self, extra: &[&str], env: &[(&str, &str)]) -> Result<()> {
        let layers = env
            .iter()
            .find(|(k, _)| *k == "VK_LOADER_LAYERS_DISABLE")
            .map_or("*", |(_, v)| v);
        let mut wm_env = vec![("VK_LOADER_LAYERS_DISABLE".to_owned(), layers.to_owned())];
        wm_env.push((
            "WM_TEST_VIRTUAL_INPUT".to_owned(),
            self.bin.join("wm-bench").display().to_string(),
        ));
        let selection = "VK_LOADER_DRIVERS_SELECT";
        let overridden = [selection, "VK_DRIVER_FILES", "VK_ICD_FILENAMES"]
            .iter()
            .any(|name| std::env::var_os(name).is_some() || self.lookup(name).is_some());

        if !overridden {
            if self.lookup("WM_COPY_FLOW_NODE") == Some("0") {
                self.env.push((selection.into(), Some("lvp_icd*".into())));
            } else if self.lookup("WM_VK_RENDER_NODE") == Some("0") {
                wm_env.push((selection.into(), "lvp_icd*".into()));
            }
        }

        let path = self.path.clone();
        let mut args: Vec<std::ffi::OsString> = [
            "--backend",
            "headless",
            "--socket",
            "wm-test",
            "--size",
            "320x240",
        ]
        .iter()
        .map(Into::into)
        .collect();
        args.extend([
            "--dump".into(),
            path.join("frame").into(),
            "--trace".into(),
            path.join("trace").into(),
        ]);
        args.extend(extra.iter().map(Into::into));
        let wm = self.wm.clone();
        let pipes = Pipes {
            stdin: false,
            stdout: true,
            stderr: true,
        };

        let mut proc = self.spawn(&wm, &args, &wm_env, pipes)?;
        self.wm_pid = proc.pid;
        let mut first = proc.stdout.take().ok_or("wm stdout")?;
        let line = wait_line(&mut first, "wm-test")?;

        if line != "wm-test\n" {
            return Err(format!("unexpected wm startup line {line:?}"));
        }

        self.wm_stdout = Some(first);
        self.wm_stderr = proc.stderr.take();

        Ok(())
    }

    /// Run `program` in the session environment plus `extra_env`; killed when the session ends.
    pub fn spawn(
        &mut self,
        program: &Path,
        args: &[impl AsRef<OsStr>],
        extra_env: &[(String, String)],
        pipes: Pipes,
    ) -> Result<Proc> {
        let mut command = Command::new(program);
        command.args(args).process_group(0);

        for (name, value) in &self.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }

        for (name, value) in extra_env {
            command.env(name, value);
        }

        slot::mark_child(&mut command);
        command
            .stdin(piped(pipes.stdin))
            .stdout(piped(pipes.stdout))
            .stderr(piped(pipes.stderr));
        let mut child = command
            .spawn()
            .map_err(|e| format!("{}: {e}", program.display()))?;
        let proc = Proc {
            pid: child.id(),
            stdin: child.stdin.take(),
            stdout: child.stdout.take().map(BufReader::new),
            stderr: child.stderr.take().map(BufReader::new),
        };

        track(child.id(), true);
        self.children.push(child);

        Ok(proc)
    }

    /// Start a `flow-client` helper with a color and arguments and wait until it has entered.
    pub fn client(&mut self, color: &str, args: &[&str]) -> Result<Proc> {
        let helper = self.bin.join("examples/flow-client");
        let mut all = vec![color];
        all.extend(args);
        let mut proc = self.spawn(
            &helper,
            &all,
            &[],
            Pipes {
                stdin: false,
                stdout: false,
                stderr: true,
            },
        )?;
        proc.wait_stderr("entered")?;

        Ok(proc)
    }

    /// Start a `wm-bench` subcommand.
    pub fn bench_tool(&mut self, args: &[&str], pipes: Pipes) -> Result<Proc> {
        let tool = self.bin.join("wm-bench");

        self.spawn(&tool, args, &[], pipes)
    }

    pub fn helper(&self) -> PathBuf {
        self.bin.join("examples/flow-client")
    }

    /// Exit through the compositor's key binding and return the trace rows (first column dropped).
    pub fn finish(&mut self) -> Result<Vec<Vec<String>>> {
        let rows = self.finish_stamped()?;

        Ok(rows
            .into_iter()
            .map(|row| row.get(1..).unwrap_or_default().to_vec())
            .collect())
    }

    /// Like `finish`, keeping the time stamp column.
    pub fn finish_stamped(&mut self) -> Result<Vec<Vec<String>>> {
        let mut stream = self.bench_tool(
            &["stream"],
            Pipes {
                stdin: true,
                stdout: true,
                stderr: false,
            },
        )?;
        stream.wait_stdout("ready")?;
        stream.send("Super+Shift+E\n")?;
        let index = self
            .children
            .iter()
            .position(|c| c.id() == self.wm_pid)
            .ok_or("wm child")?;
        let status = self.children[index].wait().map_err(|e| e.to_string())?;

        if !status.success() {
            return Err(format!("wm exited with {status}"));
        }

        if self.path.join("wm-test").exists() || self.path.join("wm-test.lock").exists() {
            return Err("wm left its socket behind".into());
        }

        let trace = fs::read_to_string(self.path.join("trace")).map_err(|e| e.to_string())?;

        Ok(trace
            .lines()
            .map(|row| row.split_whitespace().map(str::to_owned).collect())
            .collect())
    }
}

/// Process groups of every live session, so a deadline can kill them (see `external::deadline`).
pub static GROUPS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

fn track(pid: u32, on: bool) {
    if let Ok(mut groups) = GROUPS.lock() {
        groups.retain(|group| *group != pid);

        if on {
            groups.push(pid);
        }
    }
}

impl Session {
    /// Ask the compositor for a frame dump and parse it.
    pub fn frame(&self) -> Result<crate::frame::Ppm> {
        crate::frame::dump(self.wm_pid, &self.path.join("frame"))
    }

    /// Run a `wm-bench` subcommand to completion in the session environment with `extra_env`.
    pub fn run_tool(&self, args: &[&str], extra_env: &[(&str, &str)]) -> Result<()> {
        let tool = self.bin.join("wm-bench");
        let mut command = Command::new(&tool);
        command.args(args).stdout(Stdio::null());

        for (name, value) in &self.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }

        command.envs(extra_env.iter().copied());
        slot::mark_child(&mut command);
        let status = command
            .status()
            .map_err(|e| format!("{}: {e}", tool.display()))?;

        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("wm-bench {args:?} exited with {status}"))
    }

    /// Press keys through `wm-bench key`.
    pub fn send(&self, keys: &[&str]) -> Result<()> {
        let mut args = vec!["key"];
        args.extend(keys);

        self.run_tool(&args, &[])
    }

    /// Path of a file inside the session directory.
    pub fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        while let Some(mut child) = self.children.pop() {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .stderr(Stdio::null())
                .status();
            let _ = child.wait();
            track(child.id(), false);
        }

        let _ = fs::remove_dir_all(&self.path);
    }
}
