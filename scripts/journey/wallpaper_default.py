"""Owner wallpaper config (`path = @default`, solid #1e1e2e) paints behind windows."""

from visuals import BLUE, config_edit, deadline, desktop_color, replace_wallpaper

BASE = (0x1E, 0x1E, 0x2E)
OWNER = (
    "path = @default\nmode = fill\ncolor = #1e1e2e\ninterval = @default\n"
    "order = random\ntransition = fade\nduration = 600ms"
)


def default_wallpaper(desktop):
    desktop.step("owner wallpaper block paints #1e1e2e behind foot and after workspace switch")

    with config_edit(desktop, lambda config: replace_wallpaper(config, OWNER)):
        with deadline("owner default wallpaper did not paint #1e1e2e"):
            desktop_color(desktop, BASE)

        with deadline("wallpaper vanished on an empty workspace"):
            desktop_color(desktop, BASE, trigger=lambda: desktop.key("Super+2"))

        with deadline("wallpaper vanished after returning to the foot workspace"):
            desktop_color(desktop, BASE, trigger=lambda: desktop.key("Super+1"))

    desktop.step("the same wallpaper paints non-black and uniform on an HDR output")

    def hdr(config):
        return replace_wallpaper(config, OWNER) + "\noutput WM-1 {\n hdr = yes\n}\n"

    with config_edit(desktop, hdr):
        with deadline("wallpaper did not paint under HDR"):
            desktop.until_frame(
                lambda frame: (
                    len({frame.pixel(120, 120), frame.pixel(frame.width - 30, 30)}) == 1
                    and frame.pixel(120, 120) not in ((0, 0, 0), BLUE)
                )
            )

    desktop_color(desktop, BLUE)
