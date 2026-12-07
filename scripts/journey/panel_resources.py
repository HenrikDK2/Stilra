"""Verify visible headers using the panel's real kernel-counter reader."""

from itertools import groupby
from pathlib import Path

from directory_events import DirectoryEvents, OPEN
from visuals import deadline


def counter(directory, name, contents):
    update = directory / (name + ".new")
    update.write_text(contents)
    update.replace(directory / name)


def cpu(directory, busy, idle):
    # Guest time is already counted in user time.
    counter(directory, "stat", f"cpu  {busy} 0 0 {idle} 0 0 0 0 {busy} 0\n")


def memory(directory, used):
    counter(directory, "meminfo", f"MemTotal: 10000 kB\nMemAvailable: {10000 - used * 100} kB\n")


def prepare(root, env):
    directory = root / "panel-proc"
    directory.mkdir()
    cpu(directory, 0, 100)
    memory(directory, 99)
    env["WM_TEST_PANEL_PROC"] = str(directory)


def ink_runs(frame, left=0, right=None):
    right = frame.width if right is None else right
    columns = range(left, right)

    def lit(x):
        return any(min(frame.pixel(x, y)) > 150 for y in range(frame.height))

    return [tuple(run) for is_lit, run in groupby(columns, lit) if is_lit]


def readings(frame):
    groups = []

    for run in ink_runs(frame):
        if not groups or run[0] - groups[-1][-1][-1] >= 11:
            groups.append([])

        groups[-1].append(run)

    return [
        (group[0][0], tuple(run for run in group if run[0] - group[0][0] >= 19)) for group in groups
    ]


def visible(desktop, area, digits, different=None, same_value=False):
    def matches(frame):
        groups = readings(frame)

        if tuple(len(runs) for _, runs in groups) != digits:
            return False

        # Compare complete same-scale numeral and percent masks, independent of x.
        if same_value or different:
            masks = masks_of(frame, groups)

            if same_value:
                return len(set(masks)) == 1

            return masks[1] != different[1] and masks[2] != different[2]

        return True

    return desktop.region(area, matches)


def masks_of(frame, groups):
    return [
        bytes(
            min(frame.pixel(x, y)) > 150
            for y in range(frame.height)
            for x in range(runs[0][0], runs[-1][-1] + 1)
        )
        for _, runs in groups
    ]


def exercise(desktop, header_y, approach, show):
    area = (104, header_y + 7, 250, 22)
    directory = Path(desktop.env["WM_TEST_PANEL_PROC"])

    with deadline("the dashboard did not render the requested CPU and RAM readings"):
        # A dashboard that starts reading only after the click will see the
        # same counters twice. Prime while closed, then open with new counters.
        with DirectoryEvents(directory, OPEN) as events:
            approach()
            names = events.names()
            assert next(names) == b"stat"
            assert next(names) == b"meminfo"
            cpu(directory, 9, 191)
            show()

        original = visible(desktop, area, (4, 2, 3))
        original_groups = readings(original)

        cpu(directory, 17, 283)
        memory(directory, 98)
        steady = visible(desktop, area, (4, 2, 3), different=masks_of(original, original_groups))
        assert [x for x, _ in readings(steady)] == [x for x, _ in original_groups]

        cpu(directory, 27, 373)
        wider_cpu = visible(desktop, area, (4, 3, 3))
        assert readings(wider_cpu)[2][0] > original_groups[2][0]

        memory(directory, 100)
        wider_ram = visible(desktop, area, (4, 3, 4))
        assert [x for x, _ in readings(wider_ram)] == [x for x, _ in readings(wider_cpu)]

        cpu(directory, 127, 373)
        visible(desktop, area, (4, 4, 4), same_value=True)
