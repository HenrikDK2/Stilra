"""Generate and share immutable wallpaper fixtures across private bench sessions."""

import hashlib
import os
from pathlib import Path
import subprocess as sp
import tempfile


WALLPAPER_SEED = "29"
WALLPAPER_CACHE = "WM_BENCH_WALLPAPER_CACHE"


def wallpaper_image(binary, directory, size):
    """Reuse an immutable PPM within a run. Every session still loads its own client."""
    cache = os.environ.get(WALLPAPER_CACHE)

    if not cache:
        image = directory / "desktop.ppm"
        sp.run([binary, "wallpaper", size, WALLPAPER_SEED, image], check=True)
        return image

    identity = binary.stat()
    inputs = (binary.resolve(), identity.st_dev, identity.st_ino, identity.st_mtime_ns, size)
    key = hashlib.sha256(repr((inputs, WALLPAPER_SEED)).encode()).hexdigest()
    cache_dir = Path(cache)
    cache_dir.mkdir(exist_ok=True)
    image = cache_dir / f"{key}.ppm"

    if not image.exists():
        with tempfile.TemporaryDirectory(dir=cache_dir) as scratch:
            generated = Path(scratch) / "desktop.ppm"
            sp.run([binary, "wallpaper", size, WALLPAPER_SEED, generated], check=True)
            generated.replace(image)

    return image
