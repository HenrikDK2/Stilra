//! Every thread's capability sets, read from `/proc/self/task/*/status`.

use std::{fs, io};

/// One thread's capability sets as the kernel reports them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskCaps {
    pub tid: i32,
    pub inheritable: u64,
    pub permitted: u64,
    pub effective: u64,
    pub bounding: u64,
    pub ambient: u64,
}

impl TaskCaps {
    /// Whether `bit` is in the inheritable, permitted, effective or ambient set, or, with
    /// `bounding`, in the bounding set.
    pub fn holds(&self, bit: u64, bounding: bool) -> bool {
        let sets = self.inheritable | self.permitted | self.effective | self.ambient;
        sets & bit != 0 || (bounding && self.bounding & bit != 0)
    }
}

/// The sets of every thread of this process. Threads that exit meanwhile are left out.
pub fn tasks() -> io::Result<Vec<TaskCaps>> {
    let mut tasks = Vec::new();

    for entry in fs::read_dir("/proc/self/task")? {
        let entry = entry?;
        let Some(tid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };

        match fs::read_to_string(entry.path().join("status")) {
            Ok(status) => tasks.push(parse(tid, &status).ok_or_else(|| {
                io::Error::other(format!("task {tid}: no capability lines in status"))
            })?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }

    Ok(tasks)
}

/// Parses the `Cap*` lines of a `status` file.
pub(super) fn parse(tid: i32, status: &str) -> Option<TaskCaps> {
    let field = |name: &str| {
        status.lines().find_map(|line| {
            let value = line.strip_prefix(name)?.strip_prefix(':')?.trim();
            u64::from_str_radix(value, 16).ok()
        })
    };

    Some(TaskCaps {
        tid,
        inheritable: field("CapInh")?,
        permitted: field("CapPrm")?,
        effective: field("CapEff")?,
        bounding: field("CapBnd")?,
        ambient: field("CapAmb")?,
    })
}
