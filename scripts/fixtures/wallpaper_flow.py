"""Wallpaper client flows against a private headless compositor."""

import subprocess as sp



def launch(s, binary, line, *args):
    env = {"WAYLAND_DEBUG": "1", "XDG_CONFIG_HOME": str(s.path / "wallpaper-config")}
    p = s.process([binary, *args], env=env, stderr=sp.PIPE)
    line(p.stderr, rb"wl_surface.*\.enter")

    return p


# ImageMagick reference RGB rasters, composited over #1e1e2e.
PNG_HASH = {0: '759d750a4eb096f1118f9538831c343c21086dd1be718a914c2b65183370a667', 2: 'aff442406dc75006228aa45faab7c0ea0f9c67e106e629062018d8046f7f1c1c', 3: '07252484c7c7f73c63257230df738cce7f6dcbf612ed6096f3d61bfe85bcc7ea', 4: '7613c74b102f246dd26bdfd569cc43ce0529a1bc0cdbafcf08ed0f4852d48a96', 6: 'ead1e1486d11159dd20fb69564cdacb5b9d6e8c2f26aae7de53c3cf941411c1d'}
