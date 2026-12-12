# Wine Mono keyboard compatibility for x86-64

Use this optional runtime if a CefSharp login field gets a caret but ignores text
and the launcher log reports `InvalidProgramException` in
`CefBrowserHostWrapper:GetCefKeyboardModifiers` at a `switch` instruction.

The AMD64 JIT in Wine Mono 11.3.0 rejects the 64-bit selector emitted by
C++/CLI. The patch checks the full unsigned value before indexing the jump
table. It leaves 32-bit selectors unchanged. No Stilra module imports this build.

## Install for one Faugus app

Close the app and stop its prefix. Use a dedicated Wine Mono prefix because
every Mono app in it will use this runtime. Choose the directory containing
`drive_c` and `system.reg` (sometimes the `pfx` subdirectory) and the selected
Proton runner containing `files/share/wine/mono/wine-mono-11.3.0`.

From the repository root, replace both paths and run as your usual user.

```sh
nix-build ./nix/wine-mono -o result-wine-mono
./result-wine-mono/bin/wine-mono-prefix install "/path/to/app/pfx" "/path/to/proton-cachyos"
```

The build downloads the pinned Wine Mono source release and uses its bundled
LLVM-MinGW. The helper copies the runner's matching support files and the new
64-bit runtime into `drive_c/windows/mono/mono-2.0` (about 230 MiB). It refuses
an existing local runtime. Launcher files and the shared runner stay unchanged.

Start the launcher normally. Type dummy text in the login field and clear it
without submitting. This only tests local text entry.

## Undo

Stop the prefix first. Run this before switching to another Mono version.

```sh
./result-wine-mono/bin/wine-mono-prefix undo "/path/to/app/pfx"
```

This moves the private copy to a printed backup directory and restores the
runner's normal runtime lookup. The helper refuses unmarked or replaced DLLs.

## Regression check

The build exercises setup, duplicate refusal, incomplete input, symlinks and
rollback on a temporary prefix. In a disposable test prefix, compile
`SwitchCheck.cs` using Wine Mono's `mcs.exe -platform:x64`. Running the result
checks 22 switch inputs, including values whose low 32 bits match a valid case.
