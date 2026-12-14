# NixOS

[Add the flake input](nix.md#nix-configuration) and
[allow Stilra's packages](nix-setup.md#overview), then enable the module in your
NixOS configuration (`inputs` must be available, for example through `specialArgs`):

```nix
{ inputs, ... }:
{
  imports = [ inputs.stilra.nixosModules.stilra ];
  programs.stilra.enable = true;
  services.displayManager.defaultSession = "stilra";
}
```

Apply your NixOS configuration and choose **Stilra** at login. The module installs
the desktop session and configures the lock-screen PAM service and enabled portals.

## Optional settings

- `services.stilra.greeter.enable = true;` enables Stilra's greetd login screen.
- `programs.stilra.installDefaults = true;` installs system-wide settings;
  personal settings take precedence.
- `programs.stilra.components.screenshot = false;` is an example of disabling
  a desktop component. Keep NixOS and Home Manager component choices consistent.

[Module source](../../nix/nixos.nix) · [First login](../testing/hardware-test.md#first-login) ·
[Personal settings](nix-setup.md)
