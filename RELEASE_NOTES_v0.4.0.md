# Redline v0.4.0

Major performance, visual quality, VRAM management, and TrueKeys compatibility update on top of `v0.3.2`, adapting verified improvements from `Kosko4578/yotikz` (`v4.0`–`v4.3`, `GPL-3.0-or-later`).

> **Note:** This release updates `crates/larp-shader` (`LAYER_VALUES`, `WINDOWS`, `OwnWaves`, temporal/Wave32 rules). **Shaders are translated again once** on first launch after updating (run **Prepare Shaders** in the launcher once or allow a longer first load).
>
> **Important:** Redline contains **zero** game files, keys, SDK binaries, saves, logs, or third-party `.dxil`/`.dll` shader packs (and **does not bundle** `truekeys.dll`).

---

## Changes

### Tier A — CPU/GPU Draw & Barrier Optimizations
- **Per-64 KiB stripe locks for `LARP_HEAP_DIRECT` (`68cf835`, `crates/larp-gpu/src/heapfeed.rs`)**: reduces write contention across worker threads while preserving `direct::writing` / `direct::written` cut epochs (`LARP_FEED_STRIPES=0` disables).
- **`RwLock` for `VIEWS` table (`b87905a`, `7192ce1`, `crates/larp-gpu/src/descriptor.rs`)**: shared read fast path for concurrent lookups in `words_for`, `views_kept`, and `view_at`.
- **Batched legacy texture transitions (`b7d7695`, `crates/larp-gpu/src/barriers.rs`, `list.rs`)**: sends all transitions from a single title barrier call as one host barrier batch.

### Tier B — Dynamic 8 GB VRAM Budget Tracking
- **Dynamic `cardmem` → `pager` following (`be7ee14`, `crates/larp-gpu/src/cardmem.rs`, `pager.rs`)**: feeds `f.budget` into `pager::follow_card()` alongside `LARP_STREAM_START`, while strictly preserving `v0.3.2`'s `<= 8.5 GiB` `2000 MiB` safe ceiling and `xepacing.rs` `3X+` feedback-lock fix (`LARP_STREAM_FOLLOW=0` disables).

### Tier C — Shaders & Visual Quality Improvements
- **Constant buffer `WINDOWS` & `LAYER_VALUES` (`11ca758`, `789a78e`)**:
  - Adds `WINDOWS` (`1 << 13` CBV slots at `windows_slot() = heap_view_slot() + 3`, preserving `loop_report_slot` `+1` and `mesh_report_slot` `+2`) and `by_hash/windows.rs` (`LARP_CONSTANT_WINDOWS=0|all`).
  - Adds 32-bit `LAYER_VALUES` (`2_000_000`) in `SLOT_SHIFTS` driving `haze.rs` (1920px reference haze blur width, `LARP_HAZE_BLUR`) and `grain.rs` (0.5x `CS_FinalGather` probe jitter, `LARP_LIGHT_GRAIN`).
- **Replacement shaders (`789a78e`, `shaders/replace/`)**:
  - `52a86f2c41d1882b.compute.hlsl`: sun shadow min-max mipmap center sampling fix.
  - `68029c67dca01425.compute.hlsl`: upscaled distance haze blur width scaling.
  - `final_picture.hlsli` (`6318f669e4f17d65` / `7c649c422f6208e4.pixel.hlsl`): fast single-pass final picture with **zero double-sharpening** (`Mode::Rcas` runs in-pass and skips FSR RCAS / external DLSS/XeSS RCAS; `Mode::Cas`, `Mode::Nis`, `Mode::Redline` Clarity, or `LARP_FINAL_SHARPEN=0` set `STRENGTH=0.0`).
- **Temporal & Wave32 `by_hash` fixes (`11ca758`)**: `Rule::OwnWaves` for `ptfx_CS_lightAtlas_Sprite` (`0x2561af9577c47289`), `CS_ScreenProbes_TemporalResolve` soft-light stability, `CS_TemporalResolve1_Alpha` glass reflection variance floor, and Wave32 `CS_EntityFireClassify` / `CS_ProjDecalClassify` vectorized-list fixes.
- **Textures at speed (`03b5a3c`, `crates/larp-game/src/hooks.rs`, `apps/larp/src/hooks.rs`)**: keeps streamed textures sharp while driving fast (`LARP_TEXTURES_AT_SPEED=0` restores default demotion).
- **RX 6600 RDNA 2 Safety**: `LARP_AMD_FAST_FP` and `LARP_F16_ALU` defaults remain **OFF**.

### TrueKeys Compatibility Fix ([#8](https://github.com/xSavunBeyHD/redline/issues/8), [#9](https://github.com/xSavunBeyHD/redline/issues/9))
- **`LARP_MNK=0` and `prompts` movie hook bypass (`9b85b95`)**: `apply_truekeys_compat()` now sets `LARP_MNK=0` and `LARP_PROMPTS=off` alongside `LARP_MOUSE_RAW_THREAD=0` (preserving explicit user overrides), and `apps/larp/src/run.rs` skips hooking `input_icons` when `LARP_MNK=0` (unless a PlayStation controller is connected) so TrueKeys' `input_icons_truekeys.gfx` loads cleanly without collision.

---

## Attributions (`GPL-3.0-or-later`)
- Adapted optimizations, shader improvements, and replacement shaders from [Kosko4578/yotikz](https://github.com/Kosko4578/yotikz) (`v4.0`–`v4.3`, `GPL-3.0-or-later`).
- Preserves prior `v0.3.x` attributions (`PengVIn 0.3.2`, `d3d6687`, `GPL-3.0-or-later`).

## Verification
- `cargo test -p larp-shader`: **346 passed, 0 failed**.
- `cargo test -p larp-gpu`: `pager` (26), `descriptor` (23), `sharpen` (11), `fsr` (11), `xepacing` (9), `barriers` (20), `heapfeed` (29) — **129/129 passed**.
- `launcher/src-tauri`: `truekeys` (6), `stream_budget` (1) — **7/7 passed**.
- Verify `Redline-v0.4.0-win64.zip` against `SHA256SUMS.txt`:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\Redline-v0.4.0-win64.zip
  ```
- Embedded Build ID matches between `redline.exe` and `redline-launcher.exe` (`CLEAN_CHECK=PASS`, **0** `.dxil`/game/cache/log/`truekeys.dll` files).
