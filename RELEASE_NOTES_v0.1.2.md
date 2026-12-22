# Redline v0.1.2

**Redline `v0.1.2`** brings the 8 GB VRAM tuning stack to **AMD RDNA 3 (`RX 7600` class)**, adds **prebuilt static BLAS compaction (`LARP_RT_COMPACT_PREBUILT`)** for RDNA 2 & RDNA 3 with safe deferred GPU retirement, and accelerates empty card heap trimming under budget pressure — all with **zero shader cache rebuilds**.

## Highlights

### 1. RDNA 3 (RX 7600, 8 GB) Tight-Budget Defaults
- Extended `LARP_ALIAS_TILED_AMD=1`, `LARP_ALIAS_OVERLAP_LIMIT=0`, `LARP_SMART_TRIM`, and `LARP_VIEW_RESIDENCY` auto defaults to **`RDNA 2 || RDNA 3`** (`host_is_rdna2_or_3()`, device IDs `0x7440..=0x749F`).
- Existing environment overrides remain respected. RDNA 2-specific RT build cap (`4`) and `LARP_RT_STAGE_POST_BUILD` stay scoped to RDNA 2.
- Directly addresses the ~`1.45 GB` `AliasPool` overhead seen on RX 7600 8 GB cards in [Issue #1](https://github.com/xSavunBeyHD/redline/issues/1).

### 2. Prebuilt BLAS Compaction on RDNA 2 / RDNA 3 (`LARP_RT_COMPACT_PREBUILT`)
- Adapted from [**JCLDEVER/vodka-radeon**](https://github.com/JCLDEVER/vodka-radeon) (`1d572cb`) and `ka1qux`'s Clancy (`0d66ded8f507`) under GPL-3.0.
- Enabled by default on native Windows AMD **RDNA 2 (`RX 6000`) & RDNA 3 (`RX 7000`)**; strictly **OFF** by default on **RDNA 4 (`RX 9000`)** and Wine (`LARP_RT_COMPACT_PREBUILT=0|1` overrides).
- **Measured on RX 6600 (8 GB, `balanced`, `texture_detail=full`):** `RayTracing` pool dropped from **`692 MB` peak** (`v0.1.1`) to **`314–439 MB`** (**`−253 to −378 MB`** vs peak; `304–416 MB` in steady driving).

### 3. Prebuilt BLAS Lifetime & Double-Copy Fix (`fd93a58`)
- `PrebuiltLanded::drop` now retires old slab leases and resources via **`crate::host::retire(...)`** outside `map()`, keeping memory alive past all in-flight GPU submissions so active TLAS/ray-tracing work cannot read overwritten bytes.
- Compaction candidates are immediately marked `s.compactable = false` when queued to prevent duplicate compaction copies across consecutive frames, and automatically restored if a command list is dropped before submission.
- Verified live on RX 6600: **`0` crashes · `0 ERROR` · `0 OVERLAY_WARN` · `0 HITCH` · `0` paging stalls**.

### 4. Faster Empty Card Heap Trim & Free-Space Log Breakdown
- Lowered empty card heap idle threshold from **`1000 → 250 ms`** and trim sweep interval from **`1000 → 250 ms`** while `used > budget`, keeping up to **`4`** empty heaps per pass (list buffer `1000 ms` floor preserved).
- Added **`streamed_free_mb`** and **`heaps_free_mb`** breakdown to `card memory summary` logs.
- Steady RX 6600 driving (`balanced`, `1120×624 → 1920×1080`, `XeSS 2x`): **`level=0` throughout**, **`no_room=0`**, `card_mb=6,458–6,687 MB` (budget `6,972–7,049 MB`), **`HOST_MS` median `30.4 ms` (`32.9 FPS` real)**, **`XeSS 2x` avg `60.9` / max `68.6 FPS`**.

### 5. Zero Shader Cache Rebuild
- No changes to `crates/larp-shader` or `DxcCache` keys — upgrading from `v0.1.0` / `v0.1.1` reuses your existing compiled shaders immediately.

### Paired Launcher & Runtime
- `redline.exe` and `redline-launcher.exe` are bumped to **`v0.1.2`** and built with matching `REDLINE-BUILD-ID`.

## Download & Quick Start

1. Download **`Redline-v0.1.2-win64.zip`** and **`SHA256SUMS.txt`** below.
2. Verify the SHA-256 hash:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\Redline-v0.1.2-win64.zip
   Get-Content .\SHA256SUMS.txt
   ```
3. Extract to a standalone folder outside your game directory (e.g. `D:\Redline`).
4. Run **`redline-launcher.exe`** (GUI) or use `.\play-redline.ps1 -Game 'D:\Games\YourGameFolder'` (CLI).

## Credits & Legal Notice

- Licensed under **GPL-3.0-or-later**. See `LICENSE` and `licenses/`.
- Forked from [**VGLALALA/vodka-rdna**](https://github.com/VGLALALA/vodka-rdna) and derived from [**skuza-oss/vodka**](https://github.com/skuza-oss/vodka).
- Prebuilt BLAS compaction adapted from [**JCLDEVER/vodka-radeon**](https://github.com/JCLDEVER/vodka-radeon) (`1d572cb`) and `ka1qux`'s Clancy (`0d66ded8f507`) under GPL-3.0.
- **No game files, encryption keys, saves, shader packs, or proprietary SDK binaries are included** in this release.

Community benchmarks and diagnostic logs on **RX 6600 / RX 6600 XT / RX 7600 / RX 6700 XT / RX 6800** are welcome in Issues!
