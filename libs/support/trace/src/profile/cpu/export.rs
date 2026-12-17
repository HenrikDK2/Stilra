//! JSON export of the CPU sample store: raw addresses, module map, threads and their CPU time.
use super::{Row, STORE, Store, flush};
use crate::profile::json_string;
use std::{
    fs,
    io::{self, Write},
};

/// Sampler CPU is the drain thread's own time; the kernel's sampling cost is not visible here.
fn thread_cpu_ns() -> u64 {
    let Ok(tasks) = fs::read_dir("/proc/self/task") else {
        return 0;
    };

    tasks
        .flatten()
        .find(|task| {
            fs::read_to_string(task.path().join("comm"))
                .is_ok_and(|name| name.trim() == "profile-cpu")
        })
        .and_then(|task| fs::read_to_string(task.path().join("schedstat")).ok())
        .and_then(|text| text.split(' ').next()?.parse().ok())
        .unwrap_or(0)
}

/// `"tid":[name,utime,stime]` for every thread; times in clock ticks (1/100 s).
fn write_threads(out: &mut impl Write) -> io::Result<()> {
    let tasks = fs::read_dir("/proc/self/task")
        .into_iter()
        .flatten()
        .flatten();

    for (index, task) in tasks.enumerate() {
        let name = fs::read_to_string(task.path().join("comm")).unwrap_or_default();

        if index != 0 {
            out.write_all(b",")?;
        }

        // utime, stime: fields 14 and 15 of `stat`.
        let (user, system) = fs::read_to_string(task.path().join("stat"))
            .ok()
            .and_then(|stat| {
                let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
                Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
            })
            .unwrap_or((0u64, 0u64));

        write!(out, r#""{}":["#, task.file_name().to_string_lossy())?;
        json_string(out, name.trim())?;
        write!(out, ",{user},{system}]")?;
    }

    Ok(())
}

/// `[start,end,file_offset,path]` for each executable file mapping.
fn write_maps(out: &mut impl Write) -> io::Result<()> {
    let maps = fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let mut first = true;

    for line in maps.lines() {
        let mut fields = line.split_whitespace();
        let (Some(range), Some(perms), Some(offset)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let path = fields.nth(2).unwrap_or("");

        if !perms.contains('x') || !path.starts_with('/') {
            continue;
        }

        let (start, end) = range.split_once('-').unwrap_or(("0", "0"));

        if !first {
            out.write_all(b",")?;
        }

        first = false;
        write!(
            out,
            "[{},{},{},",
            u64::from_str_radix(start, 16).unwrap_or(0),
            u64::from_str_radix(end, 16).unwrap_or(0),
            u64::from_str_radix(offset, 16).unwrap_or(0)
        )?;
        json_string(out, path)?;
        out.write_all(b"]")?;
    }

    Ok(())
}

/// `{path: GNU build id}` of the executable file mappings, so addresses can be matched to
/// the binary that ran.
fn write_map_build_ids(out: &mut impl Write) -> io::Result<()> {
    let maps = fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let paths = maps.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let perms = fields.nth(1)?;
        let path = fields.nth(2)?;

        (perms.contains('x') && path.starts_with('/')).then_some(path)
    });

    crate::profile::write_build_ids(out, paths)
}

/// Write `{"pid","component","status",…,"maps":[…],"stacks":[…],"samples":[…]}`.
///
/// Addresses are raw; `maps` is `[start, end, file_offset, path]` for executable file
/// mappings so `stilra-profile` can turn them into functions and `file:line`.
pub fn write_samples(out: &mut impl Write, component: &str) -> io::Result<()> {
    flush();
    let guard = STORE.lock().unwrap();
    let empty = Store::default();
    let store = guard.as_ref().unwrap_or(&empty);
    write!(out, r#"{{"pid":{},"component":"#, std::process::id())?;
    json_string(out, component)?;
    out.write_all(br#","status":"#)?;
    json_string(
        out,
        if store.status.is_empty() {
            "not started"
        } else {
            &store.status
        },
    )?;
    write!(
        out,
        concat!(
            r#","hz":{},"lost":{},"uncovered_threads":{},"dropped_rows":{},"#,
            r#""kernel_included":{},"kernel_samples":{},"#,
            r#""started_ns":{},"drain_cpu_ns":{},"store_bytes":{},"threads":{{"#
        ),
        store.hz,
        store.lost,
        store.uncovered,
        store.dropped_rows,
        store
            .kernel_included
            .map_or("null", |on| if on { "true" } else { "false" }),
        store.kernel_rows,
        store.started_ns,
        thread_cpu_ns(),
        store.rows.capacity() * size_of::<Row>()
            + store
                .stacks
                .iter()
                .map(|stack| stack.len() * 8)
                .sum::<usize>()
    )?;

    write_threads(out)?;
    out.write_all(br#"},"maps":["#)?;
    write_maps(out)?;
    out.write_all(br#"],"build_ids":{"#)?;
    write_map_build_ids(out)?;
    out.write_all(br#"},"stacks":["#)?;

    for (index, stack) in store.stacks.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(out, "{stack:?}")?;
    }

    out.write_all(br#"],"samples":["#)?;

    for (index, row) in store.rows.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(
            out,
            "[{},{},{},{},{}]",
            row.time_ns,
            row.tid(),
            row.stack as i64,
            row.source,
            u8::from(row.kernel())
        )?;
    }

    writeln!(out, "]}}")
}
