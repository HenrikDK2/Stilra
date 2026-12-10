"""Environment variables a journey case needs in the session it starts."""

from pathlib import Path


def apply(env, cases, panel_cases, environ):
    """Add the per-case variables for `cases` to `env`."""
    if panel_cases.intersection(cases):
        env["WM_TEST_TIME_SCALE"] = environ.get("WM_TEST_TIME_SCALE", "8")

        if "dock-peek" in cases:
            # Real fade durations: the case samples the frames between rest and peeked.
            env["WM_TEST_TIME_SCALE"] = "1"

        env["WM_PANEL_MEASURE"] = "1"

    if "windows" in cases:
        env["STILRA_PROFILE_RING_MIB"] = "1"

    if "xwayland-glamor-fallback" in cases:
        # Force the glamor path without a render node; the fake Xwayland fails unless `-shm`.
        fake = Path(__file__).with_name("xwayland_glamor_fake")
        env["WM_TEST_XWAYLAND_GLAMOR"] = "1"
        env["PATH"] = f"{fake}:{env.get('PATH', environ.get('PATH', ''))}"

    if "profile-session" in cases or "terminal" in cases:
        env["STILRA_PROFILE"] = "1"

    if "profile-gpu" in cases:
        env.update(
            STILRA_PROFILE_GPU="1", WM_TEST_GPU_PROFILE="1", MESA_SHADER_CACHE_DISABLE="true"
        )
        # The heap sampler otherwise starts with the capture; the case checks heap call sites,
        # so sample from startup and densely enough for a short run.
        env.setdefault("STILRA_HEAP_SAMPLE_KIB", "16")
