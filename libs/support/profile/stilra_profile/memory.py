"""Attribute proportional resident memory to Linux mappings and trace owners."""

from collections import defaultdict
import re

from . import memory_components, memory_tree
from .resources import gpu_memory_regions

HEADER = re.compile(r"^[0-9a-f]+-[0-9a-f]+ \S+ \S+ (\S+) (\d+)\s*(.*)$")
FIELDS = {"Size": "mapped_kib", "Rss": "rss_kib", "Pss": "pss_kib", "Swap": "swap_kib"}


def mapping(name):
    if name.startswith("[stack"):
        return "Stacks", ""

    if name.startswith(("/dev/dri/", "/dev/kfd", "/dev/nvidia")):
        return "GPU driver mappings", name.removesuffix(" (deleted)")

    if name.startswith(("/dmabuf", "dmabuf:", "/anon_inode:dmabuf", "/drm", "[drm")):
        return "DMA-BUF / DRM GEM", name.removesuffix(" (deleted)")

    if name.startswith(
        (
            "/memfd:",
            "memfd:",
            "/dev/shm/",
            "/SYSV",
            "[anon_shmem:",
            "/tmp/wayland-shm",
            "/dev/zero (deleted)",
        )
    ):
        return "SHM / memfd", name.removesuffix(" (deleted)")

    if not name or name == "[heap]" or name.startswith("[anon:"):
        return "Heap / anonymous", ""

    if name.startswith("["):
        return "Kernel mappings", name

    return "File-backed code / data", ""


def smaps_fields(lines, fields):
    """Yield mapping headers and the requested raw fields in file order."""
    for line in lines:
        if header := HEADER.match(line):
            yield header.groups(), None, None
            continue

        field, _, value = line.partition(":")

        if field in fields:
            yield None, field, value


def mappings(path):
    rows = {}
    pools = defaultdict(set)
    row = None

    try:
        with path.open(errors="replace") as stream:
            for header, field, value in smaps_fields(stream, FIELDS):
                if header is not None:
                    device, inode, name = header
                    source, detail = mapping(name)
                    key = source, detail
                    row = rows.setdefault(key, dict.fromkeys(FIELDS.values(), 0))

                    if source == "SHM / memfd" and inode != "0":
                        pools[key].add((device, inode))
                elif row is not None:
                    row[FIELDS[field]] += int(value.split()[0])
    except OSError:
        return None

    return [
        {"source": source, "detail": detail, "pools": len(pools[source, detail]), **values}
        for (source, detail), values in sorted(rows.items())
    ]


def ranking(series):
    return sorted(series.values(), key=lambda row: (-row["peak"], row["source"]))


def update(series, key, value, **labels):
    row = series.setdefault(key, {**labels, "first": value, "last": value, "peak": value})
    row["last"] = value
    row["peak"] = max(row["peak"], value)
    row["growth"] = value - row["first"]


def update_retained(series, key, value, stamp, idle_periods, **labels):
    previous = series.get(key)
    elapsed_growth = value - previous["last"] if previous else 0
    before = previous.get("last_sample_ns") if previous else None
    update(series, key, value, **labels)
    row = series[key]
    row.setdefault("first_sample_ns", stamp)
    row["last_sample_ns"] = stamp
    row["samples"] = row.get("samples", 0) + 1

    if before is None or stamp is None or before >= stamp:
        return

    idle = any(span["start_ns"] <= before and stamp <= span["end_ns"] for span in idle_periods)
    phase = "idle" if idle else "other"
    growth = row.setdefault("growth_by_phase", {}).setdefault(
        phase, {"net_bytes": 0, "increases": 0, "decreases": 0, "intervals": 0}
    )
    growth["net_bytes"] += elapsed_growth
    growth["increases"] += int(elapsed_growth > 0)
    growth["decreases"] += int(elapsed_growth < 0)
    growth["intervals"] += 1


def summarize(samples, events, surfaces, idle_periods=()):
    overall = {}
    processes = {}
    identities = defaultdict(dict)
    owners = {}
    live_owners = defaultdict(set)
    sampled_owners = defaultdict(set)
    drm = {}
    apps = {row["surface_id"]: row["app_id"] for row in surfaces}

    for sample in samples:
        totals = defaultdict(int)

        for process in sample["processes"]:
            pid = process["pid"]
            identity = pid, process["started"]
            identities[pid][process["started"]] = process["name"]
            regions = defaultdict(int)

            for (_, _, region), size in gpu_memory_regions(process).items():
                regions[region] += size

            for region, size in regions.items():
                update(
                    drm,
                    (identity, region),
                    size,
                    pid=pid,
                    name=process["name"],
                    source=f"DRM {region}",
                )

            rows = process.get("memory_mappings")

            if rows is None:
                continue

            component = processes.setdefault(identity, {"sources": {}})
            component.update(
                pid=pid,
                name=process["name"],
                rollup=process["memory_rollup_kib"],
                latest_pss_kib=process["pss_kib"],
            )
            seen = set()

            for row in rows:
                source, detail = row["source"], row["detail"]
                seen.add((source, detail))
                pss = row["pss_kib"] * 1024
                totals[source] += pss
                update(
                    component["sources"],
                    (source, detail),
                    pss,
                    source=source,
                    detail=detail,
                    pools=row["pools"],
                )
                current = component["sources"][source, detail]
                current["pools"] = max(current["pools"], row["pools"])
                current["latest_mapping_kib"] = {field: row[field] for field in FIELDS.values()}
                current["peak_mapped_kib"] = max(
                    current.get("peak_mapped_kib", 0), row["mapped_kib"]
                )

            for key in component["sources"].keys() - seen:
                update(component["sources"], key, 0)
                component["sources"][key]["latest_mapping_kib"] = dict.fromkeys(FIELDS.values(), 0)

        for source in overall.keys() | totals.keys():
            update(overall, source, totals[source], source=source)

    for event in events:
        pid = event["pid"]
        generations = identities[pid]
        start = event.get("process_start_ticks")

        if start is None and len(generations) == 1:
            start = next(iter(generations))

        if start is None and len(generations) > 1:
            continue

        process_key = pid, start
        source = event["name"].removeprefix("memory:")
        stamp = round(event["ts"] * 1000) if "ts" in event else None

        if source == "Sample":
            for key in live_owners[process_key] - sampled_owners[process_key]:
                update_retained(owners, key, 0, stamp, idle_periods)

            live_owners[process_key] = sampled_owners.pop(process_key, set())
            continue

        args = event["args"]
        owner_id = args.get("id", 0)
        detail = ""

        if source.startswith("Surface "):
            surface = args["id"]
            detail = f"{apps.get(surface) or '?'} #{surface}"
        elif source.startswith("Vulkan heap "):
            detail = f"heap {owner_id}"
        elif args.get("width") and args.get("height"):
            detail = f"{args['width']}×{args['height']}"

            if owner_id:
                detail += f" · #{owner_id}"
        elif owner_id:
            detail = f"#{owner_id}"

        key = process_key, source, owner_id
        sampled_owners[process_key].add(key)
        previous = owners.get(key)

        if previous is not None and args["value"] < previous["peak"]:
            detail = previous["detail"]

        update_retained(
            owners,
            key,
            args["value"],
            stamp,
            idle_periods,
            pid=pid,
            process_start_ticks=start,
            name=generations.get(start, str(pid)),
            source=source,
            detail=detail,
        )
        owners[key]["detail"] = detail

    for component in processes.values():
        component["sources"] = ranking(component["sources"])

    diagnostics = {
        "Profiler rings reserved",
        "Profiler ring entries",
        "Vulkan heap budget",
        "Vulkan heap usage",
    }

    return {
        "overall": ranking(overall),
        "processes": list(processes.values()),
        "drm": ranking(drm),
        "owners": [
            row for row in ranking(owners) if row["source"] not in diagnostics and row["peak"]
        ],
        "diagnostics": [row for row in ranking(owners) if row["source"] in diagnostics],
    }


def line(row):
    description = " · ".join(filter(None, (row["source"], row.get("detail"))))
    pools = ""

    if row.get("pools"):
        pools = f" · {row['pools']} mapped pools ({row['peak_mapped_kib'] / 1024:.2f} MiB mapped)"

    return (
        f"{description}{pools} · {row['peak'] / 2**20:.2f} MiB peak · "
        f"{row['growth'] / 2**20:+.2f} MiB"
    )


def markdown(data):
    lines = memory_tree.markdown(data.get("idle_budget"))
    lines.extend(memory_components.markdown(data.get("component_heaps")))
    lines.extend(["", "## Memory", "", "Peak PSS and change from first to last observation."])

    if data["overall"]:
        lines.extend(f"- {line(row)}" for row in data["overall"])
    else:
        lines.append("- Mapping attribution unavailable for this capture.")

    largest = sorted(
        ((component, row) for component in data["processes"] for row in component["sources"]),
        key=lambda item: -item[1]["peak"],
    )
    lines.extend(["", "Largest resident sources by process"])
    lines.extend(
        f"- {component['name']} ({component['pid']}) · {line(row)}"
        for component, row in largest[:10]
    )

    components = sorted(data["processes"], key=lambda row: -(row["latest_pss_kib"] or 0))

    if components:
        lines.extend(["", "Latest process rollup (MiB)"])

        for component in components[:10]:
            values = " · ".join(
                f"{key} {size / 1024:.2f}"
                for key, size in component["rollup"].items()
                if size is not None
            )

            if values:
                lines.append(f"- {component['name']} ({component['pid']}) · {values}")

    if data["owners"]:
        lines.extend(["", "Tracked allocations (may overlap PSS and DRM totals)"])
        lines.extend(f"- {row['name']} ({row['pid']}) · {line(row)}" for row in data["owners"][:12])

    if data["drm"]:
        lines.extend(["", "DRM client memory by region (resident when available)"])
        lines.extend(f"- {row['name']} ({row['pid']}) · {line(row)}" for row in data["drm"][:8])

    owners_by_pid = defaultdict(list)

    for row in data["owners"]:
        owners_by_pid[row["pid"]].append(row)

    if components:
        lines.extend(["", "Top sources by process"])

        for component in components:
            pid = component["pid"]
            resident = " • ".join(line(row) for row in component["sources"][:3])
            lines.append(f"- {component['name']} ({pid}) · PSS · {resident}")

            if owners_by_pid[pid]:
                retained = " • ".join(line(row) for row in owners_by_pid[pid][:3])
                lines.append(f"  - Tracked allocations · {retained}")

    for heading, prefix in (
        ("Profiler ring storage", "Profiler"),
        ("Vulkan heap estimates", "Vulkan"),
    ):
        rows = [row for row in data["diagnostics"] if row["source"].startswith(prefix)]

        if rows:
            lines.extend(["", heading])
            lines.extend(f"- {row['name']} ({row['pid']}) · {line(row)}" for row in rows)

    return lines
