# Handoff

## Active tasks

- [ ] Investigate and fix `wm::journey_device_loss_foreign::device_loss_foreign` regression where the restored `idle` window renders solid black after `gpu_lost` + `Super+1` (`waiting for the idle window to show its content after the device loss: timed out after 4s`).
  - Passed isolated in 0.805 s on `1b9d7ad` (Round 1: pinned native-scaled uploads + staging chunk rounding).
  - Fails isolated in 9.3 s on `06b8ce3` and Round 3, including with `STILRA_SHM_COPY_THREAD=0` (so not caused by Round 3's off-loop `PixelJob`).
  - Likely interaction between `reimport_lost_pixels` (`packages/wm/wm/src/state/shm_restore.rs:30`), `Buffer::copy_damage` (`packages/wm/wm/src/handlers/surface/shm.rs:60`), `State::import_shm_image` (`packages/wm/wm/src/state/shm.rs:84`), or `draw_scene` stale hidden texture eviction (`packages/wm/wm/src/render/gpu/compose.rs:140`) / `48196d5` (`cleanup.rs`).
  - Gate: `just test-crates -p wm --test journey_device_loss_foreign` and `just test-crates -p wm`.
