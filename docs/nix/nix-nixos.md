# NixOS

After the [flake input and license setup](nix-setup.md#overview), import `inputs.stilra.nixosModules.stilra`:

```nix
{
  programs.stilra.enable = true;
  services.displayManager.defaultSession = "stilra";
}
```

Choose Stilra at login. The [module](../../nix/nixos.nix) installs its Wayland session and enabled components, configures per-session portals, and exposes Files' FileManager1 only in Stilra.

| Option | Effect |
| --- | --- |
| `programs.stilra.components.screenshot = false` | Example component opt-out; components default on. Keep NixOS/Home Manager toggles consistent. |
| `programs.stilra.installDefaults = true` | Validate/write `/etc/stilra/config`; user config wins. Greeter colors use the system theme. |
| `services.stilra.greeter.enable = true` | Enable the greetd login screen and default Stilra session; other installed Wayland sessions remain selectable. |

[Login/lock behavior](../behavior/behavior-session.md) · [VM coverage](../testing/journey-nixos-vm.md) · [First hardware login](../testing/hardware-test.md#first-login)
