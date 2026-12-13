"""Additional semantic checks for the default bench-stress reports, after digest checks."""

from pathlib import Path


def check_coverage(folder):
    folder = Path(folder)
    mixed = (folder / "stress.md").read_text().splitlines()
    for line in mixed:
        if line.startswith(
            ("WARNING:", "Frame evidence unavailable", "WM trace unavailable")
        ):
            raise ValueError(f"incomplete stress evidence: {line}")

    trials = {"cursor A/B": 48, "focus A/B": 12, "workspace": 6}
    for line in mixed:
        columns = [field.strip() for field in line.strip("|").split("|")]
        if len(columns) != 9 or columns[0] not in trials:
            continue
        n = trials.pop(columns[0])
        if (
            columns[1:4] != [str(n)] * 3
            or columns[4] != f"{n - 1}/{n - 1}"
            or columns[-1] != "complete"
        ):
            raise ValueError(f"incomplete focus trial: {line}")
    if trials:
        raise ValueError(f"missing focus trials: {sorted(trials)}")
    if not any(
        line.startswith("Animation coverage confirmed. Overlapping motion in ")
        and line.endswith("/50 input intervals.")
        for line in mixed
    ):
        raise ValueError("unconfirmed animation coverage")
    for marker in (
        "Dashboard opened and dismissed. Focus restoration: confirmed.",
        "Super+W cycled occupied workspaces and released Super.",
        "Dock preview opened and a live image was hovered.",
    ):
        if marker not in mixed:
            raise ValueError(f"missing shell confirmation: {marker}")

    firefox = (folder / "firefox-focus.md").read_text().splitlines()
    if (
        "Exact pair and pointer transitions confirmed." not in firefox
        or any(line.startswith("INCOMPLETE Firefox") for line in firefox)
        or not any(
            line.startswith("Confirmed Firefox PID ")
            and " and Task Manager PID " in line
            for line in firefox
        )
    ):
        raise ValueError("incomplete Firefox pair evidence")


if __name__ == "__main__":
    import sys

    check_coverage(sys.argv[1])
