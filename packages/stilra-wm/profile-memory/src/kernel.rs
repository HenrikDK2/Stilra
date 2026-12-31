//! Kernel truth for `memory.snapshot.json`: `/proc/self/smaps` by mapping class, allocator
//! totals, sampled heap call sites and the module map that symbolises their addresses.
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    io::{self, Write},
};

use stilra_log::StallGuard;
use stilra_sys_profiling::heap_profile;
use stilra_trace::profile::json_string;

use super::process::{Window, write_allocator};
use super::smaps::{Vma, parse};

/// glibc places non-main arenas at 64 MiB-aligned addresses; the rest of the 64 MiB
/// reservation follows as a `---p` mapping.
const ARENA_ALIGN: u64 = 64 << 20;

/// One page-table walk takes about 4 ms in the Vulkan wm; far past that is worth a warning.
const SMAPS_STALL_MS: u64 = 50;

fn class(
    vmas: &[Vma],
    index: usize,
    named: &[(usize, usize, &str)],
    owners: &HashMap<u64, u32>,
    comms: &mut HashMap<u32, String>,
) -> Cow<'static, str> {
    let vma = &vmas[index];
    let path = vma.path.as_str();
    let previous = index.checked_sub(1).map(|before| &vmas[before]);
    let next = vmas.get(index + 1);

    match path {
        "[heap]" => return Cow::Borrowed("heap:brk"),
        "[stack]" => return Cow::Borrowed("stack:main"),
        "[vdso]" | "[vvar]" | "[vvar_vclock]" | "[vsyscall]" => {
            return format!("kernel:{path}").into();
        }
        _ => {}
    }

    if let Some(name) = path.strip_prefix("[anon:") {
        let name = name.trim_end_matches(']');

        return match name.strip_prefix("stilra:") {
            Some(owner) => format!("named:{owner}").into(),
            None if name.starts_with("glibc: malloc") => Cow::Borrowed("heap:glibc-arena"),
            None => format!("named-other:{name}").into(),
        };
    }

    if vma.inode != 0
        && let Some(pid) = owners.get(&vma.inode)
    {
        let comm = comms.entry(*pid).or_insert_with(|| {
            std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default()
        });

        return format!("shm:client pid {pid} {}", comm.trim()).into();
    }

    if let Some(name) = path.strip_prefix("/memfd:") {
        let name = name.trim_end_matches(" (deleted)");

        return format!("memfd:{name}").into();
    }

    if path.starts_with("/dev/dri/") || path.starts_with("/dev/kfd") || path.contains("dmabuf") {
        return format!("gpu:{path}").into();
    }

    if path.starts_with("/dev/shm/") || path.starts_with("/SYSV") || path.starts_with("[anon_shmem")
    {
        return format!("shm:{path}").into();
    }

    if path.starts_with("anon_inode:") || path.starts_with("/anon_inode:") {
        return format!("gpu:{path}").into();
    }

    if !vma.anonymous() && !path.starts_with('[') {
        let file = path.rsplit('/').next().unwrap_or(path);

        let kind = match (vma.perms[2], vma.perms[1]) {
            (b'x', _) => "text",
            (_, b'w') => "data",
            _ => "rodata",
        };

        return format!("file:{file} {kind}").into();
    }

    if !vma.anonymous() {
        return format!("kernel:{path}").into();
    }

    // Regions this process named itself; the kernel label may be unsupported.
    if let Some((_, _, label)) = named
        .iter()
        .find(|(start, len, _)| *start < vma.end as usize && (vma.start as usize) < start + len)
    {
        return format!("named:{}", label.strip_prefix("stilra:").unwrap_or(label)).into();
    }

    if !vma.private_rw() {
        return Cow::Borrowed("anon:reserved");
    }

    let followed_by_reserve = next.is_some_and(|next| next.guard() && next.start == vma.end);

    if vma.start.is_multiple_of(ARENA_ALIGN) && (followed_by_reserve || vma.size() == ARENA_ALIGN) {
        return Cow::Borrowed("heap:glibc-arena");
    }

    // Thread stacks: a small `---p` guard directly below a 64 KiB-multiple read-write span.
    if previous
        .is_some_and(|before| before.guard() && before.end == vma.start && before.size() <= 65536)
        && (vma.size() + previous.map_or(0, Vma::size)).is_multiple_of(65536)
        && vma.size() >= 128 << 10
    {
        return Cow::Borrowed("stack:thread");
    }

    Cow::Borrowed("anon:plain")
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
pub struct ProcessMaps {
    smaps: String,
    named: Vec<(usize, usize, &'static str)>,
    owners: Vec<(u64, u32)>,
    window: Window,
}

impl ProcessMaps {
    pub fn read() -> Self {
        let start = stilra_sys::time::monotonic_ns();
        let _stall = StallGuard::start("profile", "smaps-read", SMAPS_STALL_MS);
        let smaps = super::read_proc("/proc/self/smaps");
        let named = stilra_sys::vma::regions();
        let owners = stilra_sys::vma::pool_owners();
        Self {
            smaps,
            named,
            owners,
            window: Window::since(start),
        }
    }

    /// Whether smaps was read.
    pub fn is_read(&self) -> bool {
        !self.smaps.is_empty()
    }

    pub(super) fn text(&self) -> (&str, Window) {
        (&self.smaps, self.window)
    }
}

/// `"kernel":{...}`: Rss/Pss per mapping class plus the largest unattributed anonymous
/// mappings, which a reader can match against the sampled call sites.
fn write_kernel(out: &mut impl Write, maps: &ProcessMaps) -> io::Result<()> {
    let vmas = parse(&maps.smaps);
    let named = &maps.named;
    let mut owners: HashMap<u64, u32> = HashMap::new();

    for (inode, pid) in &maps.owners {
        owners.entry(*inode).or_insert(*pid);
    }

    let mut comms: HashMap<u32, String> = HashMap::new();
    let mut classes: BTreeMap<Cow<'static, str>, Totals> = BTreeMap::new();
    let mut plain: Vec<&Vma> = Vec::new();

    for (index, vma) in vmas.iter().enumerate() {
        let name = class(&vmas, index, named, &owners, &mut comms);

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
    // perf-ok: stable order matters (ties keep input order)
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

    // perf-ok: stable order matters (ties keep input order)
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
    stilra_trace::profile::write_modules(
        out,
        vmas.iter().map(|vma| stilra_trace::profile::Mapping {
            start: vma.start,
            end: vma.end,
            offset: vma.offset,
            executable: vma.perms[2] == b'x',
            path: &vma.path,
        }),
    )?;
    out.write_all(b"],")?;
    super::libraries::write(out, &vmas)?;
    out.write_all(b"}")
}

/// Sampled live heap, by subsystem and by call chain. Frame addresses are runtime
/// addresses; `modules` maps them to files for offline symbolisation.
fn write_sites(out: &mut impl Write) -> io::Result<Window> {
    let start = stilra_sys::time::monotonic_ns();
    let snapshot = heap_profile::snapshot();
    let window = Window::since(start);
    out.write_all(br#""heap_sites":"#)?;
    stilra_trace::profile::write_heap_sites(out, &snapshot, heap_profile::enabled())?;
    Ok(window)
}

/// Appends `,"kernel":…,"allocator":…,"heap_sites":…` members to an open JSON object.
pub fn write_process(out: &mut impl Write, maps: &ProcessMaps) -> io::Result<[Window; 3]> {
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

#[cfg(test)]
mod tests;
