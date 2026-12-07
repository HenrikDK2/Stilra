"""Verify the Files double-click interval at its boundary with stamped input events."""

ROW_X, ROW_Y, PITCH = 600, 113, 48


def press(row, time):
    y = ROW_Y + PITCH * row

    return (
        f"@{time} move {ROW_X} {y}",
        f"@{time} button left down",
        f"@{time} button left up",
    )


def double_click_interval(desktop, env, config, file_window):
    folder = desktop.home / ".double-click"
    (folder / "Inner1").mkdir(parents=True)
    (folder / "Inner2").mkdir()

    with file_window(desktop, folder, env, config) as (process, trace, listed):
        desktop.step("two clicks one millisecond past 500 ms stay a selection")
        desktop.pointer(*press(0, 10000), *press(0, 10501))

        desktop.step("two clicks exactly 500 ms apart open the folder")
        desktop.pointer(*press(1, 20000), *press(1, 20500))
        listed(folder / "Inner2")
        desktop.key("Ctrl+w")
        assert process.wait(timeout=5) == 0
