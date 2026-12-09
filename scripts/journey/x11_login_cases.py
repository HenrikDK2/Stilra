"""Check the X11 dialog paths of a greeter-started session."""

import shell_cases
import visuals


def x11_dialogs(desktop):
    activation = (desktop.home / "activation").read_text().splitlines()
    assert activation[0].startswith("dbus-update-activation-environment --systemd ")
    assert activation[1:] == ["systemctl --user start stilra-session.target"], activation
    desktop.step("open an X11 dialog and check Xwayland startup diagnostics")
    dialog = "env GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none zenity --info"

    with visuals.deadline("the login wallpaper did not map"):
        shell_cases.wallpaper_pixel(desktop)

    with visuals.config_edit(
        desktop,
        lambda config: config.replace("terminal = alacritty", f"terminal = {dialog}"),
    ):
        with visuals.deadline("the X11 dialog did not map"):
            frame = desktop.until_frame(lambda _: True)
            center = (frame.width // 4, frame.height // 4, frame.width // 2, frame.height // 2)
            background = frame.crop(*center)
            desktop.until_frame(
                lambda frame: frame.crop(*center).max_difference(background) > 40,
                trigger=lambda: desktop.key("Super+Return"),
            )

        desktop.key("Escape")

    diagnostics = (desktop.home / "session.stderr").read_text(errors="replace")
    assert "the -nolock option can only be used by root" not in diagnostics, diagnostics[-4000:]

    with visuals.deadline("the shortcut X11 dialog did not close"):
        desktop.golden(center, background, tolerance=5)

    desktop.step("open an X11 dialog through private D-Bus activation")

    def activate():
        desktop.run(
            "dbus-send",
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.StartServiceByName",
            "string:org.stilra.JourneyX11",
            "uint32:0",
        )

    try:
        with visuals.deadline("the D-Bus activated X11 dialog did not map"):
            desktop.until_frame(
                lambda frame: frame.crop(*center).max_difference(background) > 40,
                trigger=activate,
            )
    except AssertionError as error:
        stderr = desktop.home / "x11-activation.stderr"
        raise AssertionError(error, stderr.read_text() if stderr.exists() else "") from error

    desktop.key("Escape")

    with visuals.deadline("the activated X11 dialog did not close"):
        desktop.golden(center, background, tolerance=5)

    desktop.step("open an X11 dialog through configured autostart")

    with visuals.config_edit(
        desktop, lambda config: config + f"\napp zenity {{\n start = {dialog}\n}}\n"
    ):
        with visuals.deadline("the autostart X11 dialog did not map"):
            desktop.until_frame(lambda frame: frame.crop(*center).max_difference(background) > 40)

        desktop.key("Escape")
