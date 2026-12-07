"""Use binutils to interpret perf file offsets against matching split DWARF."""

from bisect import bisect_right
from collections import defaultdict
import re


ADDRESS = re.compile(r"^0x[0-9a-f]+$")


def load_segments(binary, command):
    """Return file offset ranges and their ELF virtual addresses."""
    result = command(["readelf", "-Wl", binary])
    segments = {}

    for line in result.stdout.splitlines():
        fields = line.split()

        if fields[:1] == ["LOAD"] and len(fields) >= 8 and "E" in fields[6:-1]:
            offset, address, _, size = (int(field, 16) for field in fields[1:5])
            segments[offset] = (offset + size, address)

    return segments


def inline_names(binary, debug, offsets, command):
    segments = load_segments(binary, command)
    starts = sorted(segments)
    lookup = {}

    for offset in offsets:
        index = bisect_right(starts, offset) - 1

        if index >= 0:
            base = starts[index]
            finish, address = segments[base]

            if offset < finish:
                lookup[address + offset - base] = offset

    if not lookup:
        return {}, "no executable ELF segment for sampled offsets"

    result = command(
        ["addr2line", "-a", "-f", "-i", "-C", "-e", debug],
        input="".join(f"{address:x}\n" for address in lookup),
    )

    if result.returncode:
        return {}, result.stderr.strip() or "addr2line failed"

    functions = defaultdict(list)
    lines = iter(result.stdout.splitlines())
    offset = None

    for line in lines:
        if ADDRESS.fullmatch(line):
            offset = lookup.get(int(line, 16))
        else:
            next(lines, None)  # addr2line prints one source line after every function.

            if offset is not None and line != "??":
                functions[offset].append(line)

    return functions, None


def resolve_split(rows, debug_files, problems, command):
    """Replace physical frames where matching DWARF names the inline chain."""
    offsets = defaultdict(set)

    for row in rows:
        for frame in row["leaf_first"]:
            if frame["dso"] in debug_files and frame["offset"] is not None:
                offsets[frame["dso"]].add(frame["offset"])

    inlines = {}

    for binary, addresses in offsets.items():
        names, problem = inline_names(binary, debug_files[binary], addresses, command)
        inlines[binary] = names

        if problem:
            problems.append(f"{binary}: {problem}")

    for row in rows:
        frames = []

        for frame in row["leaf_first"]:
            offset = frame.pop("offset")
            names = inlines.get(frame["dso"], {}).get(offset, ())

            if names:
                frames.extend(
                    {**frame, "function": name, "inline": index < len(names) - 1}
                    for index, name in enumerate(names)
                )
            else:
                frames.append(frame)

        row["leaf_first"] = frames
