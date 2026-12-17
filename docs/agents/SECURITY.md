# Security method

Used by the [harden workflow](workflows/harden.md).

## Weights

- sec: critical ×8, high ×5, medium ×3, low ×1.
- bug: crash or data loss ×4, wrong behaviour ×2, cosmetic ×1.
- ×2 on either class if reachable from an untrusted client or file.

## Row classes

- `sec`: a defect an attacker or unprivileged party can trigger to read, write, escalate or crash beyond its rights, including any memory-safety defect.
- `bug`: any other defect.

## Security-sensitive areas

- Greeter and login.
- Lock and DPMS.
- Polkit.
- Portal.
- Wayland and IPC protocol parsing.
- File-manager share-guard.
- Capabilities (CAP_SYS_NICE).
- Cache trust.
- `unsafe` code.
- Nix service units.

## Review gate

- Opus design review (at most 1 page) before code.
- Opus code review after.
- Only APPROVE lands on dev and advances staging.
