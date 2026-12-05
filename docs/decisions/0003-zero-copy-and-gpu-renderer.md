# 0003: Zero-copy buffers, direct scanout, Vulkan renderer

2026-12-04, accepted (lead; owner goal: fastest compositor on the market). Plan and estimates: `docs/research/2026-12-04-zero-copy-gpu-plan.md`.

## Decision

- Add `linux-dmabuf` v4 and `wp_presentation`.
- Direct scanout of an opaque top surface that covers the output: headless and nested present the client buffer; KMS uses the primary plane behind `--scanout auto|off` (default off until the owner's hardware run passes).
- Vulkan renderer through in-house FFI in `libs/platform/sys/src/vk/` (dlopen, render node only, implicit layers disabled before any thread starts). Selected with `--renderer software|vulkan|auto`; `auto` picks Vulkan only after `just bench` shows a win on every row.
- Software renderer stays: pixel reference, fallback on device loss, default for `just test`.
- Never read GPU memory from the CPU; dumps and fallbacks go through a GPU copy.

## Consequences

- New unsafe FFI surface in `stilra-sys` (dma-buf ioctls, PRIME, Vulkan); every FFI struct has size and offset asserts.
- GPU flows run as a separate suite (lavapipe) until they fit the per-flow budget.
- KMS scanout, fences and GPU targets need the owner's hardware run.
