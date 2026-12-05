# Polkit authentication dialog

![1920 × 1080 reference frame from the private authority flow](reference.png)

The session agent opens one keyboard-exclusive overlay on the focused output. The centered card is up to 384 logical pixels wide and fits its contents. It shows the authority message, account name, answer field and two buttons. The title’s info button reveals action metadata. The account line opens a picker when several identities are eligible. Additional PAM prompts and errors expand the card as needed. Enter submits a nonempty answer from the field. Escape cancels.

Build with `nix build .#polkit`, or install `desktop`. The Home Manager and NixOS modules install it with `programs.stilra.components.polkit = true;`. Set the option to false to omit it. On NixOS, enable `security.polkit.enable = true;` on the host. Other distributions need polkit, logind and the distribution-provided setuid helper. wm starts the installed agent. For another compositor, run `stilra-polkit` in the graphical session and terminate it on logout. Disable any other session authentication agent first. A registration conflict leaves the screen clear and produces one diagnostic.

Helper lookup checks `/run/wrappers/bin` first, followed by distribution libexec paths. Set `STILRA_POLKIT_HELPER` to an absolute, administrator-controlled path for other layouts. Current helpers take the cookie on stdin. Set `STILRA_POLKIT_COOKIE_MODE=argv` only for older helpers that require it. On such systems the cookie can appear in the process argument list.

Use `just flow polkit-success` for the headless reference. Set `STILRA_POLKIT_SIZE=1920x1080` and `STILRA_POLKIT_SCREENSHOT=/tmp/polkit.ppm` to save the frame.
