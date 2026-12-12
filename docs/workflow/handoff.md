# Handoff

## Active tasks

- [x] Restore idle windows after GPU loss when a released SHM buffer was destroyed. Recovery checks the saved row hashes before displaying the pixels. Changed data or missing hashes on a destroyed buffer still require a client repaint. The device-loss and hidden-commit journeys and WM library tests passed under QEMU with lavapipe. The full WM suite remains unverified.
