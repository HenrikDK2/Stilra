"""Report sections built from per-surface evidence on the costly-client rows.

Gate bit names mirror `gate` in `packages/wm/wm/src/state/lazy.rs`.
"""

from collections import Counter, defaultdict

GATE_BITS = (
    "no-gpu",
    "size",
    "alpha",
    "buffer-ten-bit",
    "hidden",
    "ten-bit",
    "pixels-lost",
    "captured",
    "resample",
    "solid",
    "color",
    "hdr",
    "held",
    "dmabuf",
    "native-scaled",
    "effects",
    "banner",
    "capture-blocks",
    "texture",
    "diff",
    "corners",
)


EVENTS = {
    "surface-lazy-gate",
    "surface-buffer-viewport",
    "surface-viewport-fallback",
    "surface-upload-path",
    "surface-oversized",
}
FALLBACKS = {
    1: "geometry changed this commit",
    2: "buffer size unknown",
    3: "geometry does not fit the buffer",
}


def blank():
    return {
        "upload": Counter(),
        "gate_bits": {},
        "gate_mask": None,
        "gate_since": None,
        "gate_dwell_us": Counter(),
        "viewport": None,
        "viewport_fallback": Counter(),
        "oversized": None,
    }


def upload(total, args):
    total["bytes"] += args.get("arg1", 0)
    total["rects"] += args.get("arg2", 0)
    total["pool_hits"] += args.get("arg3", 0) >> 32
    total["pool_misses"] += args.get("arg3", 0) & 0xFFFFFFFF


def dwell(row, until_us):
    """Charge the time since the last gate change to its state: `lazy` (mask 0) and each set bit."""
    if row["gate_since"] is None or row["gate_mask"] is None:
        return

    elapsed = max(0, until_us - row["gate_since"])
    mask = row["gate_mask"]
    row["gate_dwell_us"].update(
        {"lazy": elapsed} if mask == 0 else {bit: elapsed for bit in range(32) if mask >> bit & 1}
    )
    row["gate_since"] = until_us


def observe(row, name, args, ts_us=0):
    if name == "surface-lazy-gate":
        dwell(row, ts_us)
        mask = args["arg1"]
        row["gate_since"] = ts_us
        row["gate_mask"] = mask
        row["gate_bits"].update({bit: 1 for bit in range(32) if mask >> bit & 1})
    elif name == "surface-buffer-viewport":
        row["viewport"] = {
            "surface_pixels": args["arg1"],
            "x": args["arg2"] >> 32,
            "y": args["arg2"] & 0xFFFFFFFF,
            "width": args["arg3"] >> 32,
            "height": args["arg3"] & 0xFFFFFFFF,
        }
    elif name == "surface-upload-path":
        row["upload"]["staged_bytes"] += args["arg1"]
        row["upload"]["pinned_bytes"] += args["arg2"]
    elif name == "surface-viewport-fallback":
        row["viewport_fallback"][args["arg1"]] += 1
    else:
        row["oversized"] = {"width": args["arg1"], "height": args["arg2"], "limit": args["arg3"]}


def evidence(row, end_us=0):
    """Close the open gate interval at `end_us` (capture end) and drop builder state."""
    dwell(row, end_us)
    out = {
        key: dict(row[key]) if key in ("upload", "viewport_fallback") else row[key]
        for key in blank()
    }
    out["viewport_fallback"] = {
        FALLBACKS.get(reason, f"reason {reason}"): count
        for reason, count in out["viewport_fallback"].items()
    }
    out.pop("gate_since")
    dwell_us = out.pop("gate_dwell_us")
    out["gate_dwell_ms"] = {
        key if key == "lazy" else bit_name(key): round(value / 1000, 3)
        for key, value in dwell_us.items()
    }

    return out


def bit_name(bit):
    bit = int(bit)  # report.json round-trips keys as strings
    return GATE_BITS[bit] if bit < len(GATE_BITS) else f"bit{bit}"


def why_not_lazy(clients):
    """Per app: surfaces blocked by each gate bit, and surfaces whose last mask was 0."""
    apps = defaultdict(lambda: {"surfaces": 0, "lazy": 0, "bits": Counter(), "dwell": Counter()})

    for row in clients:
        if row.get("gate_mask") is None:
            continue

        app = apps[row["app_id"] or "?"]
        app["surfaces"] += 1
        app["lazy"] += row["gate_mask"] == 0
        app["bits"].update(dict.fromkeys(row["gate_bits"], 1))
        app["dwell"].update(row.get("gate_dwell_ms", {}))

    return {
        name: {
            "surfaces": app["surfaces"],
            "lazy": app["lazy"],
            "bits": dict(app["bits"]),
            "dwell_ms": dict(app["dwell"]),
        }
        for name, app in sorted(apps.items(), key=lambda item: -item[1]["surfaces"])
    }


def upload_rows(clients):
    return [row for row in clients if row.get("upload", {}).get("bytes")]


def markdown(data):
    clients = data["costly_clients"]
    lines = []

    if rows := upload_rows(clients):
        lines += [
            "",
            "## Surface uploads",
            "",
            "| Surface | Uploads | Full | Bytes | Rects | Staging pool hit/miss "
            "| Staged / pinned bytes | GPU copy ms |",
            "| --- | ---: | ---: | ---: | ---: | --- | --- | ---: |",
        ]

        for row in sorted(rows, key=lambda row: -row["upload"]["bytes"])[:12]:
            counts = row["counts"]
            upload = row["upload"]
            full = counts.get("full-upload", 0)
            total = full + counts.get("damage-upload", 0)
            app = (row["app_id"] or "?").replace("|", "&#124;")
            pool = f"{upload.get('pool_hits', 0)}/{upload.get('pool_misses', 0)}"
            lines.append(
                f"| {app} #{row['surface_id']} | {total} | {full} | {upload['bytes']:,} | "
                f"{upload.get('rects', 0)} | {pool} | "
                f"{upload.get('staged_bytes', 0):,} / {upload.get('pinned_bytes', 0):,} | "
                f"{upload.get('gpu_copy_ns', 0) / 1e6:.3f} |"
            )

    if apps := why_not_lazy(clients):
        lines += ["", "## Why not lazy", ""]

        for name, app in list(apps.items())[:12]:
            bits = ", ".join(
                f"{bit_name(bit)} ×{count}"
                for bit, count in sorted(app["bits"].items(), key=lambda item: -item[1])
            )
            total = sum(app["dwell_ms"].values())
            held = ", ".join(
                f"{key} {100 * ms / total:.0f}%"
                for key, ms in sorted(app["dwell_ms"].items(), key=lambda item: -item[1])[:4]
                if total
            )
            lines.append(
                f"- {name} · {app['lazy']}/{app['surfaces']} surfaces textured-only now · "
                f"{bits or 'never blocked'}" + (f" · dwell {held}" if total else "")
            )

    if viewports := [row for row in clients if row.get("viewport")]:
        lines += ["", "## Viewport damage", ""]

        for row in viewports[:12]:
            view = row["viewport"]
            buffer = row.get("buffer") or {}
            area = (buffer.get("width") or 0) * (buffer.get("height") or 0)
            mapped = view["width"] * view["height"]
            ratio = f"{100 * mapped / area:.1f}% of buffer" if area else "buffer size unknown"
            lines.append(
                f"- {row['app_id'] or '?'} #{row['surface_id']} · surface damage "
                f"{view['surface_pixels']} px → buffer {view['width']}×{view['height']}"
                f"+{view['x']}+{view['y']} ({ratio})"
            )

    if fallbacks := [row for row in clients if row.get("viewport_fallback")]:
        lines += ["", "## Viewport damage fallbacks (whole buffer uploaded)", ""]
        lines.extend(
            f"- {row['app_id'] or '?'} #{row['surface_id']} · "
            + ", ".join(f"{why} ×{count}" for why, count in row["viewport_fallback"].items())
            for row in fallbacks[:12]
        )

    if oversized := [row for row in clients if row.get("oversized")]:
        lines += ["", "## Oversized surfaces (WM-16)", ""]
        lines.extend(
            f"- {row['app_id'] or '?'} #{row['surface_id']} · "
            f"{row['oversized']['width']}×{row['oversized']['height']} exceeds the "
            f"{row['oversized']['limit']} px texture edge; not drawn"
            for row in oversized[:12]
        )

    return lines
