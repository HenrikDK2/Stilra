//! Capture clients and small session helpers of bench-capture.

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::frame::wait_exit;
use crate::session::Session;
use crate::umbrella::flow::send_keys;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

pub const WARMUP: usize = 8;
pub const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
pub const SOURCES: [&str; 3] = ["output", "window", "hidden"];
pub const CONTENTS: [&str; 3] = ["full", "window", "typing"];
pub const VULKAN: [(&str, &str); 2] = [
    ("WM_VK_RENDER_NODE", "0"),
    ("VK_LOADER_LAYERS_DISABLE", "*"),
];

pub type Rows = Vec<Vec<String>>;

pub const STDOUT: Pipes = Pipes {
    stdin: false,
    stdout: true,
    stderr: false,
};

pub const STDIN_STDERR: Pipes = Pipes {
    stdin: true,
    stdout: false,
    stderr: true,
};

pub const STDIN_STDOUT: Pipes = Pipes {
    stdin: true,
    stdout: true,
    stderr: false,
};

/// Content environment of a workload name (bench_capture_portal.CONTENT).
pub fn content(name: &str) -> [(&'static str, &'static str); 2] {
    match name {
        "full" => [("WM_BENCH_CONTENT", "photo"), ("WM_BENCH_DAMAGE", "full")],
        "window" => [("WM_BENCH_CONTENT", "text"), ("WM_BENCH_DAMAGE", "25%")],
        _ => [("WM_BENCH_CONTENT", "text"), ("WM_BENCH_DAMAGE", "cell")],
    }
}

/// Width and height of a `WxH` size.
pub fn dimensions(size: &str) -> Result<(usize, usize)> {
    let (width, height) = size.split_once('x').ok_or("size is not WxH")?;
    let parse = |text: &str| {
        text.parse::<usize>()
            .map_err(|e| format!("size {size}: {e}"))
    };

    Ok((parse(width)?, parse(height)?))
}

/// Run a `wm-bench` subcommand with extra environment, then wait for it to exit.
pub fn run_tool(
    session: &mut Session,
    bin: &Path,
    args: &[&str],
    env: &[(String, String)],
) -> Result<()> {
    let tool = bin.join("wm-bench");
    let mut proc = session.spawn(&tool, args, env, STDOUT)?;
    let mut rest = Vec::new();

    // The tool prints nothing; EOF on its pipe means it exited.
    if let Some(stdout) = proc.stdout.as_mut() {
        stdout.read_to_end(&mut rest).map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// Move the virtual pointer to output coordinates; `size` is the coordinate space.
pub fn pointer_move(
    session: &mut Session,
    bin: &Path,
    size: Option<&str>,
    at: (usize, usize),
) -> Result<()> {
    let env: Vec<(String, String)> = size
        .map(|size| ("WM_BENCH_SIZE".to_owned(), size.to_owned()))
        .into_iter()
        .collect();

    run_tool(
        session,
        bin,
        &["pointer", "move", &at.0.to_string(), &at.1.to_string()],
        &env,
    )
}

/// `wm-bench surface MODE` with its stdout piped; the surface announces itself with `enter`.
pub fn surface(session: &mut Session, mode: &str) -> Result<Proc> {
    session.bench_tool(&["surface", mode], STDOUT)
}

/// A capture client; window sources pick the only toplevel (no app id).
pub fn capture_client(
    session: &mut Session,
    kind: &str,
    source: &str,
    output: usize,
) -> Result<Proc> {
    let helper = session.helper();

    let args: Vec<String> = if source != "output" {
        let mode = if kind == "shm" {
            "capture-window".to_owned()
        } else {
            format!("capture-window-{kind}")
        };

        vec![mode, "-".into(), String::new()]
    } else if let Some(rest) = kind.strip_prefix("wlr-") {
        vec![format!("screencopy-{rest}"), "-".into()]
    } else {
        vec![format!("capture-{kind}"), "-".into()]
    };
    let env = [("WM_TEST_CAPTURE_OUTPUT".to_owned(), output.to_string())];
    let mut client = session.spawn(&helper, &args, &env, STDIN_STDERR)?;
    client.wait_stderr("capture ready")?;

    // A hidden window streams from another workspace.
    if source == "hidden" {
        send_keys(session, &["Super+2"])?;
    }

    Ok(client)
}

/// Ask the client for one frame and wait until the compositor has it requested.
pub fn request(client: &mut Proc) -> Result<()> {
    client.send("f\n")?;
    client.wait_stderr("capture requested")?;

    Ok(())
}

/// Wait for the client's delivery line.
pub fn delivered(client: &mut Proc) -> Result<()> {
    client.wait_stderr("captured ")?;

    Ok(())
}

/// Exit status of a client that was started through the session.
pub fn exit_status(client: &Proc) -> Result<i32> {
    wait_exit(client.pid, Duration::from_secs(30))
}

/// Rows of the trace named `name`.
pub fn events<'a>(rows: &'a Rows, name: &'a str) -> impl Iterator<Item = &'a Vec<String>> {
    rows.iter()
        .filter(move |row| row.first().is_some_and(|first| first == name))
}

/// Integer value of `row[index]` after the `prefix`, in microseconds.
pub fn micros(row: &[String], index: usize, prefix: &str) -> Result<f64> {
    let field = row.get(index).ok_or_else(|| format!("short row {row:?}"))?;
    let nanos: i64 = field
        .strip_prefix(prefix)
        .unwrap_or(field)
        .parse()
        .map_err(|e| format!("{field}: {e}"))?;

    Ok(nanos as f64 / 1000.0)
}

/// The last `count` items (Python `values[-count:]`).
pub fn last_n<T: Clone>(values: &[T], count: usize) -> Vec<T> {
    values[values.len().saturating_sub(count)..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn micros_strips_the_prefix_and_scales_nanoseconds() {
        let row = ["capture-frame".to_owned(), "copy-ns=2500".to_owned()];

        assert_eq!(micros(&row, 1, "copy-ns=").unwrap(), 2.5);
        assert!(micros(&row, 2, "copy-ns=").is_err());
    }

    #[test]
    fn last_n_keeps_everything_when_short() {
        assert_eq!(last_n(&[1, 2, 3], 2), vec![2, 3]);
        assert_eq!(last_n(&[1], 5), vec![1]);
    }

    #[test]
    fn dimensions_split_the_size() {
        assert_eq!(dimensions("5120x1440").unwrap(), (5120, 1440));
        assert!(dimensions("1920").is_err());
    }
}
