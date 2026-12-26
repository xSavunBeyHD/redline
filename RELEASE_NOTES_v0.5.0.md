# Redline v0.5.0

Cache safety, PSO hit-rate observability, and tighter 8 GB VRAM management update on top of `v0.4.0`, tuned and verified live on **AMD Radeon RX 6600 8 GB (RDNA 2)** / **Intel Core i5-14400F** / **16 GB RAM** (Win11 24H2).

> **Note:** **Zero shader rebuild required** (`crates/larp-shader` and `DxcCache` are untouched). Existing shader and PSO caches keep working immediately.
>
> **Important:** Redline contains **zero** game files, keys, SDK binaries, saves, logs, or third-party `.dxil`/`.dll` shader packs (and **does not bundle** `truekeys.dll`).

---

## Changes

### Cache Safety & Observability (Phase 1)
- **AMD `DxcCache` / `DxCache` working-set RAM trim (`a8668af`, `crates/larp-gpu/src/drivercache.rs`)**: extends `is_driver_cache()` to recognize `\amd\dxccache\` and `\amd\dxcache\` alongside `\nvidia\dxcache\`, trimming cold mapped driver cache pages from system RAM via `VirtualUnlock` (read-only; never mutates disk files). Live RX 6600 / 16 GB RAM test trimmed **1,152 MB** with `0` skipped pieces.
- **PSO blob cache hit-rate logging (`a8668af`, `crates/larp-gpu/src/pipeline/blobs.rs`)**: adds `hit_rate_pct()` and upgrades the summary line to `info!` level so every run reports exact `loaded_with_blob`, `made_without`, `hit_rate`, `damaged`, and `refused` counts (**`100.0%` hit rate** on warm RX 6600 test: `12,855 / 12,855`, `0` damaged, `0` refused).
- **Launcher AMD `DxcCache` & `C:` free-space guard (`a8668af`, `launcher/src-tauri/src/pcsetup/rdna.rs`, `platform/windows/checks.rs`)**: warns under **System (PC Setup)** when `%LOCALAPPDATA%\AMD\DxcCache >= 2 GiB` or the system drive drops below `20 GB` free (TDR risk when `C:` fills up), adds `AMD\DxcCache` to Windows Defender exclusion targets, and displays the safe NTFS Junction relocation command (AMD exposes no public env var to redirect `DxcCache`).

### 8 GB VRAM Budget & Trim Controls (Phase 2)
- **Preemptive 10% headroom on `< 8.5 GiB` GPUs (`5d6b81a`, `crates/larp-gpu/src/cardmem.rs`)**: tight-budget cards reserve `(budget / 10).clamp(512 MiB, 768 MiB)` instead of `budget / 32`, targeting `~6,308 MB` on RX 6600's `~7,009 MB` OS budget (`>= 8.5 GiB` cards and explicit `LARP_CARD_HEADROOM_MB` overrides stay unchanged).
- **Preemptive `pager::follow_card` trimming (`5d6b81a`, `crates/larp-gpu/src/pager.rs`)**: begins smoothly trimming streaming category budgets once `used > target` (before hitting the OS budget cliff `card`), preserving the `4 s` cooldown, `512 MiB` hysteresis band, and `SMALL_CATEGORY <= 64 MiB` map/UI protection (`LARP_STREAM_FOLLOW=0` disables).
- **Tight-card `Pool::Copies` caps (`c2ea993`, `e4c321f`, `crates/larp-gpu/src/cardmem.rs`, `shadow.rs`)**: lowers `< 8.5 GiB` `placement_cap` from `80%` to `50%` (`LARP_PLACE_CAP_PCT=10..90`) and `CARD_MOST` from `1024 MiB` to `320 MiB` (`LARP_CARD_COPIES_MB=64..4096`). `>= 8.5 GiB` cards stay unchanged.
- **Reverted experiment (`3547084`)**: reverted `c622c51` (`skip_slab` / `WINDOW_MAPPED_MOST_TIGHT`) after live A/B confirmed the remaining `~697 MB` of `Pool::Copies` comes from mandatory GPU-owned `owned_title_buffer()` allocations.

### Safety & Compatibility
- **RDNA 2 Safety**: `LARP_AMD_FAST_FP` and `LARP_F16_ALU` defaults remain **OFF**.
- **Classic lighting, shadows & mods**: classic visuals and `mods\winmm.dll` remain intact.

---

## Attributions (`GPL-3.0-or-later`)
- Preserves attributions from `v0.4.0` and earlier releases ([Kosko4578/yotikz](https://github.com/Kosko4578/yotikz), `PengVIn`, `jaxe`, `skuza-oss/vodka`, `GPL-3.0-or-later`).
- Cache/VRAM architecture informed by `vkd3d-proton`, `DXVK`, `yotikz`, `PengVIn`, and `recompdev/tequila` research notes (zero foreign monoliths, branding, or shader forks embedded).

## Verification (RX 6600 8 GB, `1472×832 → 1080p`, `FSR 3.1.6`, `XeSS 2x`)
- Live gameplay (`phase2b-test.log`): **`24.7–30.1` real / `48–58` FG FPS**, **`100.0%` PSO cache hit rate** (`12,855 / 12,855`), **`1,152 MB` AMD `DxcCache` trimmed from RAM**, `0` TDR / `0` hang / `0` panic.
- Unit tests: `drivercache::tests`, `pipeline::blobs::offline_tests::hit_rate_handles_zero_and_mixed_counts`, `cardmem::tests` (17/17), `pager::tests`, `card_copies_cap_override_parses_and_clamps_safely`, `launcher` `pcsetup::rdna::tests` (4/4) — all passed.
- `cargo check -p larp-gpu -p larp` — passed.
- Verify `Redline-v0.5.0-win64.zip` against `SHA256SUMS.txt`:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\Redline-v0.5.0-win64.zip
  ```
- Embedded Build ID matches between `redline.exe` and `redline-launcher.exe`.
