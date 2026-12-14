//! Kernel truth for `memory.snapshot.json`: `/proc/self/smaps` by mapping class, allocator
//! totals, sampled heap call sites and the module map that symbolises their addresses.
use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use stilra_sys_profiling::heap_profile;
use stilra_trace::profile::json_string;

use super::process::{Window, write_allocator};
use super::smaps::{Vma, parse};

/// glibc places non-main arenas at 64 MiB-aligned addresses; the rest of the 64 MiB
/// reservation follows as a `---p` mapping.
const ARENA_ALIGN: u64 = 64 << 20;

fn class(
    vmas: &[Vma],
    index: usize,
    named: &[(usize, usize, &str)],
    owners: &[(u64, u32)],
) -> String {
    let vma = &vmas[index];
    let path = vma.path.as_str();
    let previous = index.checked_sub(1).map(|before| &vmas[before]);
    let next = vmas.get(index + 1);

    match path {
        "[heap]" => return "heap:brk".into(),
        "[stack]" => return "stack:main".into(),
        "[vdso]" | "[vvar]" | "[vvar_vclock]" | "[vsyscall]" => return format!("kernel:{path}"),
        _ => {}
    }

    if let Some(name) = path.strip_prefix("[anon:") {
        let name = name.trim_end_matches(']');

        return match name.strip_prefix("stilra:") {
            Some(owner) => format!("named:{owner}"),
            None if name.starts_with("glibc: malloc") => "heap:glibc-arena".into(),
            None => format!("named-other:{name}"),
        };
    }

    if vma.inode != 0
        && let Some((_, pid)) = owners.iter().find(|(inode, _)| *inode == vma.inode)
    {
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();

        return format!("shm:client pid {pid} {}", comm.trim());
    }

    if let Some(name) = path.strip_prefix("/memfd:") {
        let name = name.trim_end_matches(" (deleted)");

        return format!("memfd:{name}");
    }

    if path.starts_with("/dev/dri/") || path.starts_with("/dev/kfd") || path.contains("dmabuf") {
        return format!("gpu:{path}");
    }

    if path.starts_with("/dev/shm/") || path.starts_with("/SYSV") || path.starts_with("[anon_shmem")
    {
        return format!("shm:{path}");
    }

    if path.starts_with("anon_inode:") || path.starts_with("/anon_inode:") {
        return format!("gpu:{path}");
    }

    if !vma.anonymous() && !path.starts_with('[') {
        let file = path.rsplit('/').next().unwrap_or(path);

        let kind = match (vma.perms[2], vma.perms[1]) {
            (b'x', _) => "text",
            (_, b'w') => "data",
            _ => "rodata",
        };

        return format!("file:{file} {kind}");
    }

    if !vma.anonymous() {
        return format!("kernel:{path}");
    }

    // Regions this process named itself; the kernel label may be unsupported.
    if let Some((_, _, label)) = named
        .iter()
        .find(|(start, len, _)| *start < vma.end as usize && (vma.start as usize) < start + len)
    {
        return format!("named:{}", label.strip_prefix("stilra:").unwrap_or(label));
    }

    if !vma.private_rw() {
        return "anon:reserved".into();
    }

    let followed_by_reserve = next.is_some_and(|next| next.guard() && next.start == vma.end);

    if vma.start.is_multiple_of(ARENA_ALIGN) && (followed_by_reserve || vma.size() == ARENA_ALIGN) {
        return "heap:glibc-arena".into();
    }

    // Thread stacks: a small `---p` guard directly below a 64 KiB-multiple read-write span.
    if previous
        .is_some_and(|before| before.guard() && before.end == vma.start && before.size() <= 65536)
        && (vma.size() + previous.map_or(0, Vma::size)).is_multiple_of(65536)
        && vma.size() >= 128 << 10
    {
        return "stack:thread".into();
    }

    "anon:plain".into()
}

#[derive(Default)]
struct Totals {
    mappings: u64,
    size_kib: u64,
    rss: u64,
    pss: u64,
    pss_anon: u64,
    pss_shmem: u64,
    private: u64,
    swap: u64,
}

/// `/proc/self/smaps` and the region tables, read on the loop thread right after the gauges.
/// The dump worker formats them later; read there, a surface buffer made or freed meanwhile
/// counted on the kernel side only and opened a pixel-ledger gap the gauges never had.
pub(in crate::profile) struct ProcessMaps {
    smaps: String,
    named: Vec<(usize, usize, &'static str)>,
    owners: Vec<(u64, u32)>,
    window: Window,
}

impl ProcessMaps {
    pub(in crate::profile) fn read() -> Self {
        let start = stilra_sys::time::monotonic_ns();
        let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap_or_default();
        let named = stilra_sys::vma::regions();
        let owners = stilra_sys::vma::pool_owners();
        Self {
            smaps,
            named,
            owners,
            window: Window::since(start),
        }
    }
}

/// `"kernel":{...}`: Rss/Pss per mapping class plus the largest unattributed anonymous
/// mappings, which a reader can match against the sampled call sites.
fn write_kernel(out: &mut impl Write, maps: &ProcessMaps) -> io::Result<()> {
    let vmas = parse(&maps.smaps);
    let (named, owners) = (&maps.named, &maps.owners);
    let mut classes: BTreeMap<String, Totals> = BTreeMap::new();
    let mut plain: Vec<&Vma> = Vec::new();

    for (index, vma) in vmas.iter().enumerate() {
        let name = class(&vmas, index, named, owners);

        if name == "anon:plain" {
            plain.push(vma);
        }

        let totals = classes.entry(name).or_default();
        totals.mappings += 1;
        totals.size_kib += vma.size() / 1024;
        totals.rss += vma.rss;
        totals.pss += vma.pss;
        totals.pss_anon += vma.pss_anon;
        totals.pss_shmem += vma.pss_shmem;
        totals.private += vma.private;
        totals.swap += vma.swap;
    }

    let mut ranked: Vec<_> = classes.iter().collect();
    ranked.sort_by_key(|(name, totals)| (std::cmp::Reverse(totals.pss), *name));
    write!(out, r#""kernel":{{"vmas":{},"classes":["#, vmas.len())?;

    for (position, (name, totals)) in ranked.iter().enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"class":"#)?;
        json_string(out, name)?;
        write!(
            out,
            concat!(
                r#","mappings":{},"size_kib":{},"rss_kib":{},"pss_kib":{},"#,
                r#""pss_anon_kib":{},"pss_shmem_kib":{},"private_kib":{},"swap_kib":{}}}"#
            ),
            totals.mappings,
            totals.size_kib,
            totals.rss,
            totals.pss,
            totals.pss_anon,
            totals.pss_shmem,
            totals.private,
            totals.swap
        )?;
    }

    plain.sort_by_key(|vma| std::cmp::Reverse(vma.pss));
    out.write_all(br#"],"top_plain_anon":["#)?;

    for (position, vma) in plain.iter().take(24).enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        write!(
            out,
            r#"{{"start":"{:#x}","size_kib":{},"pss_kib":{}}}"#,
            vma.start,
            vma.size() / 1024,
            vma.pss
        )?;
    }

    out.write_all(b"],\"modules\":[")?;
    let mut bases: BTreeMap<&str, (u64, u64)> = BTreeMap::new();

    // The load base is the offset-0 mapping; code and data segments follow it.
    for vma in vmas.iter().filter(|vma| vma.path.starts_with('/')) {
        let entry = bases.entry(vma.path.as_str()).or_insert((u64::MAX, 0));

        if vma.offset == 0 {
            entry.0 = entry.0.min(vma.start);
        }

        entry.1 = entry.1.max(vma.end);
    }

    bases.retain(|_, (base, _)| *base != u64::MAX);

    for (position, (path, (base, end))) in bases.iter().enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"path":"#)?;
        json_string(out, path)?;
        write!(out, r#","base":"{base:#x}","end":"{end:#x}"}}"#)?;
    }

    out.write_all(b"]}")
}

/// Sampled live heap, by subsystem and by call chain. Frame addresses are runtime
/// addresses; `modules` maps them to files for offline symbolisation.
fn write_sites(out: &mut impl Write) -> io::Result<Window> {
    const SITES: usize = 250;
    let start = stilra_sys::time::monotonic_ns();
    let snapshot = heap_profile::snapshot();
    let window = Window::since(start);
    let mut by_subsystem: BTreeMap<&str, u64> = BTreeMap::new();

    for site in &snapshot.sites {
        *by_subsystem.entry(site.subsystem.name()).or_default() += site.live_bytes;
    }

    write!(
        out,
        concat!(
            r#""heap_sites":{{"enabled":{},"mean_bytes":{},"live_samples":{},"#,
            r#""dropped":{},"running_s":{},"estimated_live_bytes":{},"by_subsystem":{{"#
        ),
        heap_profile::enabled(),
        snapshot.mean_bytes,
        snapshot.live_samples,
        snapshot.dropped,
        snapshot.running_s,
        snapshot
            .sites
            .iter()
            .map(|site| site.live_bytes)
            .sum::<u64>()
    )?;

    for (position, (name, bytes)) in by_subsystem.iter().enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        write!(out, r#""{name}":{bytes}"#)?;
    }

    out.write_all(b"},\"sites\":[")?;

    for (position, site) in snapshot.sites.iter().take(SITES).enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        write!(
            out,
            concat!(
                r#"{{"live_bytes":{},"samples":{},"recent_bytes":{},"oldest_age_s":{},"#,
                r#""subsystem":"{}","frames":["#
            ),
            site.live_bytes,
            site.samples,
            site.recent_bytes,
            site.oldest_age_s,
            site.subsystem.name()
        )?;

        for (index, frame) in site.frames.iter().enumerate() {
            if index != 0 {
                out.write_all(b",")?;
            }

            write!(out, r#""{frame:#x}""#)?;
        }

        out.write_all(b"]}")?;
    }

    out.write_all(b"]}")?;
    Ok(window)
}

/// Appends `,"kernel":…,"allocator":…,"heap_sites":…` members to an open JSON object.
pub(in crate::profile) fn write_process(
    out: &mut impl Write,
    maps: &ProcessMaps,
) -> io::Result<[Window; 3]> {
    out.write_all(b",")?;
    write_kernel(out, maps)?;
    let start = stilra_sys::time::monotonic_ns();
    let allocator = heap_profile::allocator_stats();
    let window = Window::since(start);
    out.write_all(br#","allocator":"#)?;
    write_allocator(out, allocator)?;
    out.write_all(b",")?;
    let sites = write_sites(out)?;
    Ok([maps.window, window, sites])
}
