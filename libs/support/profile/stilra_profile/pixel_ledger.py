"""Reconcile the wm's `stilra:pixels` gauges with the kernel's `named:pixels` mapping class.

Every `PixelStorage` (`stilra_sys::memory::PixelMemory`) is an anonymous mapping named
`stilra:pixels`; the gauges below are the ones `packages/wm/wm/src/profile/memory.rs` emits for
such storage (mapped length). A gap beyond `LIMIT` means a holder has no gauge yet (transient
close-animation ghosts and window-capture staging are the known ungauged ones; pages a replaced
surface left pinned for an upload in flight are gauged as pinned pixels), or mapped pages
were never touched (tracked above PSS, bounded by the class's mapped size).
"""

GAUGES = (
    "memory:Surface pixel copy",
    "memory:Surface DMA-BUF fallback image",
    "memory:Surface parked unscaled pixels",
    "memory:Surface CPU reader copy",
    "memory:SHM row-diff scratch",
    "memory:Software canvas",
    "memory:HDR output buffer",
    "memory:Pinned pixels awaiting the GPU",
)
LIMIT = 0.05
PAGE = 4096


def reconcile(snapshot):
    """Tracked vs kernel bytes for `named:pixels`, or None without kernel classes."""
    kernel = (snapshot or {}).get("kernel") or {}
    row = next((r for r in kernel.get("classes", ()) if r["class"] == "named:pixels"), None)

    if not kernel.get("classes"):
        return None

    rows = {}

    for gauge in snapshot.get("categories", ()):
        if gauge["name"] in GAUGES and gauge.get("bytes"):
            entry = rows.setdefault(gauge["name"], {"bytes": 0, "count": 0, "pages": 0})
            entry["bytes"] += gauge["bytes"]
            entry["count"] += 1
            entry["pages"] += -(-gauge["bytes"] // PAGE)

    # Each gauge is one mapping of whole pages: count it as the kernel does. Byte totals left a
    # 116 KiB scratch at 114 KiB (-1.7%), one stray page from the limit.
    tracked = sum(entry["pages"] for entry in rows.values()) * PAGE // 1024
    pss = row["pss_kib"] if row else 0
    size = row["size_kib"] if row else 0
    gap = (tracked - pss) / pss if pss else (0.0 if not tracked else None)

    return {
        "kernel_pss_kib": pss,
        "kernel_size_kib": size,
        "mappings": row["mappings"] if row else 0,
        "tracked_kib": tracked,
        "gap_fraction": gap,
        "limit": LIMIT,
        "within_limit": gap is not None and abs(gap) <= LIMIT,
        "gauges": dict(sorted(rows.items(), key=lambda item: -item[1]["bytes"])),
    }


def markdown(ledger):
    if not ledger:
        return []

    gap = ledger["gap_fraction"]
    verdict = "ok" if ledger["within_limit"] else "GAP"
    lines = [
        "",
        f"stilra:pixels: kernel PSS {ledger['kernel_pss_kib'] / 1024:.1f} MiB "
        f"({ledger['mappings']} maps, {ledger['kernel_size_kib'] / 1024:.1f} MiB mapped) · "
        f"gauges {ledger['tracked_kib'] / 1024:.1f} MiB · "
        + (f"{100 * gap:+.1f}%" if gap is not None else "untracked")
        + f" (limit ±{100 * ledger['limit']:.0f}%) · {verdict}",
    ]
    lines.extend(
        f"- {name.removeprefix('memory:')} · {entry['bytes'] / 1024**2:.1f} MiB · "
        f"{entry['count']} holders"
        for name, entry in ledger["gauges"].items()
    )

    return lines
