"""Turn raw sampled addresses into functions and `file:line` with addr2line and split debug info."""

import os
import re
from bisect import bisect_right
from collections import Counter, defaultdict
from pathlib import Path

from .perf import checked_debug, command, elf_id
from .perf_symbols import load_segments

MAX_ADDRESSES = 150_000
ADDRESS = re.compile(r"^0x[0-9a-f]+$")


def debug_roots():
    extra = [Path(p) for p in os.environ.get("NIX_DEBUG_INFO_DIRS", "").split(os.pathsep) if p]
    extra += [Path(p) for p in os.environ.get("STILRA_DEBUG_DIRS", "").split(os.pathsep) if p]

    return extra + [Path("/run/current-system/sw/lib/debug"), Path("/usr/lib/debug")]


def symbolize(path, offsets, problems):
    """Map file offsets of one module to `[(function, file, line)]`, innermost first."""
    build_id = elf_id(path)
    debug = None

    if build_id:
        debug, rejected = checked_debug(build_id, debug_roots())
        problems.extend(f"mismatched split symbols: {candidate}" for candidate in rejected)

    target = str(debug or path)

    if not Path(path).is_file():
        problems.append(f"mapped file gone: {path}")
        return {}

    segments = load_segments(path, command)
    starts = sorted(segments)
    by_vaddr = {}

    for offset in offsets:
        index = bisect_right(starts, offset) - 1

        if index >= 0:
            finish, vaddr = segments[starts[index]]

            if offset < finish:
                by_vaddr[vaddr + offset - starts[index]] = offset

    if not by_vaddr:
        return {}

    result = command(
        ["addr2line", "-a", "-f", "-i", "-C", "-e", target],
        input="".join(f"{vaddr:x}\n" for vaddr in by_vaddr),
    )

    if result.returncode:
        problems.append(f"{path}: {result.stderr.strip() or 'addr2line failed'}")
        return {}

    if not debug:
        problems.append(f"{path}: no split debug info for build-id {build_id}; names only")

    names = defaultdict(list)
    lines = iter(result.stdout.splitlines())
    offset = None

    for line in lines:
        if ADDRESS.fullmatch(line):
            offset = by_vaddr.get(int(line, 16))
            continue

        place = next(lines, "??:0")
        file, _, number = place.rpartition(":")
        number = number.split()[0] if number else "0"
        number = int(number) if number.isdigit() else 0

        if offset is not None and line != "??":
            names[offset].append((line, file if file != "??" else "", number))

    return names


class Module:
    def __init__(self, maps):
        self.maps = sorted(maps)
        self.starts = [row[0] for row in self.maps]

    def locate(self, address):
        index = bisect_right(self.starts, address) - 1

        if index >= 0:
            start, end, offset, path = self.maps[index]

            if address < end:
                return path, address - start + offset

        return None, None


def resolve(data, problems):
    """Return `{address: [(function, file, line)]}` for every address in sampled stacks."""
    module = Module(data["maps"])
    wanted = Counter()

    for row in data["samples"]:
        if 0 <= row[2] < len(data["stacks"]):
            for depth, address in enumerate(data["stacks"][row[2]]):
                wanted[address - 1 if depth else address] += 1

    addresses = [address for address, _ in wanted.most_common(MAX_ADDRESSES)]
    grouped = defaultdict(dict)
    owner = {}

    for address in addresses:
        path, offset = module.locate(address)

        if path:
            grouped[path][offset] = address
            owner[address] = (path, offset)

    table = {}

    for path, offsets in grouped.items():
        names = symbolize(path, offsets, problems)

        for offset, address in offsets.items():
            if offset in names:
                table[address] = names[offset]
            else:
                table[address] = [(f"{Path(path).name}+{offset:#x}", "", 0)]

    return table
