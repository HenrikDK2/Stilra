"""Tier-2 journey selection hook for `just gate --changed`.

Tier-1 Rust journey cases run in the `tests` stage (nextest over the affected crates and their
reverse dependencies). The `journey` stage runs `journey-boot gate`, the real-session cases, and
is needed only when the change touches code those sessions run.
"""

BOOT_PREFIXES = (
    "libs/support/journey-boot/",
    "libs/support/profile/",
    "libs/platform/",
    "packages/wm/",
    "packages/greeter/",
    "packages/lock-screen/",
    "packages/notifications/",
    "packages/panel/",
    "packages/file-manager/",
    "examples/",
    "Cargo.lock",
    "rust-toolchain.toml",
)


def journey_needed(changes):
    """True when the change touches tier-2 session code; None (no change list) means full."""
    if changes is None:
        return True

    return any(str(path).startswith(BOOT_PREFIXES) for path in changes)
