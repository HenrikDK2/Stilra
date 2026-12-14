# Dependencies

Stilra keeps its dependency set deliberate. Before adding a crate, check the [dependency register](../../scripts/checks/dependency-register.toml), which records the existing choices and their reasons. The `check-deps` check keeps it aligned with the lockfile.

Third-party code covers areas such as Wayland protocols, image decoding, text shaping and cryptography. Other mechanisms, including D-Bus, X11 integration and font rasterization, are implemented in-tree. Reuse an existing implementation where it fits.

New dependencies must also follow the [component and library boundaries](component-boundaries.md#constraints). Record the reason for an addition and any relevant performance comparison in the register.
