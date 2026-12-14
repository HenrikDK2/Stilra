# NixOS VM

`just vm-test` builds the [session driver](../../nix/tests/session.nix) in the [dev shell](../development/dev-shell.md). Full coverage needs usable `/dev/kvm`; otherwise exit 0/`vm-test REDUCED` means greeter boot proof only. [CI](../development/dev-shell.md#ci-verification) requires KVM.

| Guest coverage | Subtest |
| --- | --- |
| Late virtio DRM; existing greeter draws, private cache writable | display arrives at the greeter |
| Soft reboot: new greeter/same kernel; keyboard login | soft reboot at the greeter; authenticate at the greeter |
| Real greetd/PAM reject wrong password, accept correct | authenticate at the greeter |
| Secret Service login unlock; VPN secret survives reboot | store a VPN password in the PAM login keyring; unlock the VPN login keyring after reboot |
| Virtio input reaches compositor/Files | virtio pointer and keyboard |
| Foot survives Files stop; scope ends on logout | keep a Files terminal after stopping its launcher service |
| Polkit cancel denies; PAM authorizes root command | cancel and authenticate pkexec |
| Lock takes focus; password unlocks | lock and unlock session |
| Restore user-manager environment; greeter starts Weston | start Weston after logout |
| Alternate-session portal activation refused; FileManager1 absent, no new logs | reject Stilra activation in the alternate session |

Uses [vmtest, not shipping release](../development/checks.md#build-profile). Shared-desktop/presentation-feedback cases remain in [Rust journeys](journey.md); physical GPU/scanout is covered separately in [hardware reference](hardware-test.md).
