# NixOS VM

| Guest coverage | Subtest |
| --- | --- |
| Existing greeter draws after late virtio DRM output | display arrives at the greeter |
| Writable private greetd cache | display arrives at the greeter |
| Soft reboot: new greeter, same kernel, then keyboard login | soft reboot at the greeter, authenticate at the greeter |
| Real greetd/PAM reject wrong, accept correct password (greetd-command) | authenticate at the greeter |
| Password login unlocks Secret Service; VPN secret survives full reboot | store a VPN password in the PAM login keyring, unlock the VPN login keyring after reboot |
| Virtio input reaches compositor and Files (evdev-classification) | virtio pointer and keyboard |
| Foot survives Files stop; scope ends at logout | keep a Files terminal after stopping its launcher service |
| Real PolicyKit cancel/PAM authorize root command (polkit-prompt) | cancel and authenticate pkexec |
| Lock takes focus; password unlocks | lock and unlock session |
| Logout restores user-manager environment; greeter starts Weston (session-teardown) | start Weston after logout |

VM skips shared desktop/presentation-feedback cases; tier-1/tier-2 Rust cases cover headless.
