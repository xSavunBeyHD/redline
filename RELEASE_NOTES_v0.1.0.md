# Redline v0.1.0

<img src="https://raw.githubusercontent.com/xSavunBeyHD/redline/v0.1.0/docs/assets/redline-banner.png" alt="Redline v0.1.0" width="100%" />

First public release of **Redline** — an independent, GPL-3.0 Windows fork of [`VGLALALA/vodka-rdna`](https://github.com/VGLALALA/vodka-rdna) and [`skuza-oss/vodka`](https://github.com/skuza-oss/vodka) tuned specifically for **AMD RDNA 2 / 8 GB VRAM** GPUs (RX 6600 class).

> **No game files, keys, saves, caches, or proprietary SDK binaries are included in this release.** You need your own copy of the game.

---

## Highlights

### 1. Major RDNA 2 / 8 GB VRAM Reductions (`texture_detail=full`)
Verified on **AMD Radeon RX 6600 (8 GB VRAM, Navi 23)** at `1920×1080`, `series-s`, `StreamBudget=2000 MiB`:

| Metric | Baseline (`vodka-rdna` defaults) | **Redline `v0.1.0`** | Delta |
| :--- | :---: | :---: | :---: |
| **`AliasPool`** | `1,433 MB` | **`488 MB`** | **`−945 MB` (`−66%`)** |
| **Peak / Avg VRAM** | `8,107 / 7,500 MB` | **`6,830 / 6,461–6,673 MB`** *(7,070 MB max)* | **Inside OS budget** |
| **Streaming Level** | `level=4` | **`level=1–2`** | **Near mips stay full** |
| **Base Frame Time / FPS** | `47.3 ms` *(~21.1 FPS)* | **`33.5–36.0 ms` (best `30.0 ms` / `33.3 FPS`)** | **Up to `+58%` real FPS** |
| **XeSS `3x` Frame Gen** | *(FSR `2x` baseline)* | **`73.4 FPS` avg / `96.2 FPS` peak** | **`0` stutters >100 ms steady** |
| **Stability** | `0` crashes | **`0` crashes · `0 ERROR` · `0 OVERLAY_WARN`** | `pipeline_refused=344` known |

### 2. Engine & Memory Improvements
- **Auto RDNA 2 Tiled Alias Pool** (`LARP_ALIAS_TILED_AMD`, default `1` on RDNA 2 Windows Tier 2+): drops `AliasPool` from `660 MB → 488 MB` with clean shoreline and shadow output (`=0` to revert).
- **Auto Overlap Limit Tuning** (`LARP_ALIAS_OVERLAP_LIMIT`, default `0` on tight-budget RDNA 2): drops `AliasPool` from `1,433 MB → 660 MB`.
- **Smart Trim & View Residency** auto-enabled on RDNA 2 tight budgets, plus `64 MiB` initial `BLOCK_STREAMING` for `< 10 GiB` cards.
- **RT Build Cap & Staging** (`LARP_RT_STAGE_POST_BUILD=1`, concurrent build cap `4` on RDNA 2).
- **Descriptor Reader Yield** (`LARP_DESC_READ_YIELD=1`) and FG burst near-mip protection (`LARP_CARD_HEADROOM_MB`).
- **Opt-In Switches:** `LARP_1080P_UI_PLANE=0` (single-plane 1080p UI, ~64 MiB saved) and experimental `LARP_F16_ALU=1` (SM 6.2 native `half` ALU; default **`0`** to avoid the ~22-minute cold recompile).

### 3. Redesigned Redline In-Game Overlay
- Obsidian (`#0C0F14` / `#161B26`) + racing crimson (`#FF3B30` / `#E11D48`) theme across F10, F9, notices, and startup toast.
- **F10 Menu:** Left vertical category rail, rounded `#161B26` card groups, compact `REDLINE` wordmark + live **`RDNA 2 · FPS · GB`** pill, footer shortcut bar (`F10 Menü · F9 Perf · F11 FG`), and zero-cost GPU **~165 ms ease-out fade + slide** with `dt`-clamped tab indicator lerp.
- **F9 Perf Panel:** 3 px `#FF3B30` left accent rail, **live green → amber → `#FF3B30` VRAM heat bar**, crimson frametime sparkline with amber hitch spikes, and `1% low` metrics.
- **Startup Toast:** 2.5-second fade-in/out corner badge reflecting real active runtime flags (`REDLINE · RDNA 2 · Tiled Alias ON · F10 Ayarlar`).

---

## Download & Quick Start

1. Download **`Redline-v0.1.0-win64.zip`** and **`SHA256SUMS.txt`** below.
2. Verify the archive:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\Redline-v0.1.0-win64.zip
   Get-Content .\SHA256SUMS.txt
   ```
3. Extract to a folder outside your game folder (e.g. `D:\Redline`).
4. Run (add `-WithXeSS` for Intel XeSS 2x/3x frame generation):
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\play-redline.ps1 -Game 'D:\Games\YourGameFolder' -WithXeSS
   ```
5. Press **`F10`** for settings, **`F9`** for the performance overlay, and **`F11`** to dismiss alerts.

**Build ID:** `fd551d379827-20261221160756`

---

## Call for Community Benchmarks

Tested on **RX 6600 (8 GB)** so far — reports from **`RX 6600`**, **`RX 6600 XT`**, **`RX 7600`**, **`RX 6700 XT`**, and **`RX 6800`** owners are very welcome!

Please open an issue with:
1. GPU model, driver version, CPU, and RAM
2. Resolution, upscaler/FG mode (`FSR 2x` / `XeSS 2x/3x`), and any `LARP_*` overrides
3. Diagnostic log from `play-redline.ps1 -Diagnose` (`logs\redline-*.log`) — especially `AliasPool`, peak/avg `card_mb`, `level`, and frame time/stutter lines
4. Any visual glitches (water shorelines, shadows, lighting) or `LARP_ALIAS_TILED_AMD=0` vs `1` observations

---

## License & Upstream Credits

Licensed under **GPL-3.0-or-later** (`LICENSE` and `licenses/` included in the archive).
Built on [**VGLALALA/vodka-rdna**](https://github.com/VGLALALA/vodka-rdna) and [**skuza-oss/vodka**](https://github.com/skuza-oss/vodka).
