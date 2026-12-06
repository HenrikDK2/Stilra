# Polkit authentication dialog

![Authentication card from the headless private-authority journey](reference.png)

The session agent opens one keyboard-exclusive overlay on the focused output. The centered, bordered card uses the translucent theme popover fill. It is up to 384 logical pixels wide and fits the authority message, administrator account, answer field and two buttons. Details reveals the action ID and supplied metadata. The account line opens a picker when several identities are eligible. Additional PAM prompts and errors expand the card. Enter submits a nonempty answer. Escape cancels.

Build with `nix build .#polkit`, or install `desktop`. The Home Manager and NixOS modules install it with `programs.stilra.components.polkit = true;`. Set the option to false to omit it. On NixOS, enable `security.polkit.enable = true;` on the host. Other distributions need polkit, logind and the distribution-provided setuid helper. wm starts the installed agent. For another compositor, run `stilra-polkit` in the graphical session and terminate it on logout. Disable any other session authentication agent first. A registration conflict leaves the screen clear and produces one diagnostic.

Helper lookup checks `/run/wrappers/bin` first, followed by distribution libexec paths. Set `STILRA_POLKIT_HELPER` to an absolute, administrator-controlled path for other layouts. Current helpers take the cookie on stdin. Set `STILRA_POLKIT_COOKIE_MODE=argv` only for older helpers that require it. On such systems the cookie can appear in the process argument list.

Run `nix develop -c just journey polkit` to exercise the prompts at fractional scale with a private authority.
