//! JSON export of the CPU sample store: raw addresses, module map, threads and their CPU time.
use super::{Row, STORE, Store, flush};
use crate::profile::json_string;
use std::{
    fs,
    io::{self, Write},
};

/// Sampler CPU is the drain thread's own time; the kernel's sampling cost is not visible here.
pub(super) fn drain_time(path: &std::path::Path) -> Option<u64> {
    fs::read_to_string(path)
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn number(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

fn write_threads(out: &mut impl Write) -> io::Result<()> {
    let tasks = fs::read_dir("/proc/self/task")?;
    for (index, task) in tasks.enumerate() {
        let task = task?;
        let name = fs::read_to_string(task.path().join("comm")).ok();

        if index != 0 {
            out.write_all(b",")?;
        }

        // utime, stime: fields 14 and 15 of `stat`.
        let ticks: Option<(u64, u64)> =
            fs::read_to_string(task.path().join("stat"))
                .ok()
                .and_then(|stat| {
                    let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
                    Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
                });

        write!(out, r#""{}":["#, task.file_name().to_string_lossy())?;
        if let Some(name) = name {
            json_string(out, name.trim())?;
        } else {
            out.write_all(b"null")?;
        }

        if let Some((user, system)) = ticks {
            write!(out, ",{user},{system}]")?;
        } else {
            out.write_all(b",null,null]")?;
        }
    }

    Ok(())
}

/// `[start,end,file_offset,path]` for each executable file mapping.
fn write_maps(out: &mut impl Write, maps: &str) -> io::Result<()> {
    let mut paths = Vec::new();
    for map in maps
        .lines()
        .filter_map(super::super::modules::parse)
        .filter(|map| map.executable && map.path.starts_with('/'))
    {
        if !paths.is_empty() {
            out.write_all(b",")?;
        }

        write!(out, "[{},{},{},", map.start, map.end, map.offset)?;
        json_string(out, map.path)?;
        out.write_all(b"]")?;
        paths.push(map.path);
    }
    out.write_all(br#"],"build_ids":{"#)?;
    crate::profile::write_build_ids(out, paths.into_iter())
}

/// Write `{"pid","component","status",…,"maps":[…],"stacks":[…],"samples":[…]}`.
///
/// Addresses are raw; `maps` is `[start, end, file_offset, path]` for executable file
/// mappings so `stilra-profile` can turn them into functions and `file:line`.
pub fn write_samples(out: &mut impl Write, component: &str) -> io::Result<()> {
    flush();
    let (store, rows_capacity) = {
        let guard = STORE.lock().unwrap();
        let empty = Store::default();
        let store = guard.as_ref().unwrap_or(&empty);
        (
            Store {
                rows: store.rows.clone(),
                stacks: store.stacks.clone(),
                index: Default::default(),
                status: store.status.clone(),
                ..*store
            },
            store.rows.capacity(),
        )
    };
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
        number(store.drain_cpu_ns),
        rows_capacity * size_of::<Row>()
            + store
                .stacks
                .iter()
                .map(|stack| stack.len() * 8)
                .sum::<usize>()
    )?;

    write_threads(out)?;
    out.write_all(br#"},"maps":["#)?;
    write_maps(out, &fs::read_to_string("/proc/self/maps")?)?;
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

#[test]
fn unavailable_time_is_not_zero() {
    let dir = stilra_test::Sandbox::new("schedstat");
    let path = dir.join("schedstat");
    assert_eq!(number(drain_time(&path)), "null");
    fs::write(&path, "0 1 1").unwrap();
    assert_eq!(number(drain_time(&path)), "0");
}

#[test]
fn missing_binary_retains_mapping() {
    let mut out = Vec::new();
    write_maps(&mut out, "1000-2000 r-xp 0000 00:01 1 /gone file (deleted)").unwrap();
    assert_eq!(
        out,
        br#"[4096,8192,0,"/gone file (deleted)"]],"build_ids":{"#
    );
}
