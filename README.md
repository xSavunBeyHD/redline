<div align="center">

<img src="docs/assets/redline-banner.png" alt="Redline — AMD RDNA 2 / 8 GB VRAM Tuned Xbox Series Runtime" width="100%" />

<br />

[![Release](https://img.shields.io/badge/release-v0.3.1-FF3B30?style=flat-square)](https://github.com/xSavunBeyHD/redline/releases/tag/v0.3.1)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-1A1F2B?style=flat-square&logo=windows&logoColor=F4F6FA)](#quick-start)
[![GPU](https://img.shields.io/badge/tuned%20for-AMD%20RDNA%202%2F3%20%2F%208%20GB-E11D48?style=flat-square&logo=amd&logoColor=white)](#what-makes-redline-different)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-252B3B?style=flat-square)](LICENSE)

**An independent Windows compatibility runtime forked from [`VGLALALA/vodka-rdna`](https://github.com/VGLALALA/vodka-rdna) and [`skuza-oss/vodka`](https://github.com/skuza-oss/vodka), engineered specifically to make AMD RDNA 2 / 8 GB VRAM cards (RX 6600 class) run cleanly inside the OS memory budget with full near-texture detail.**

</div>

> **Legal Notice:** This repository and its releases contain **no game files, encryption keys, saves, shader packs, or proprietary SDK binaries**. You must supply your own legally obtained copy of the game. Redline is an independent open-source project unaffiliated with any game developer, publisher, console vendor, AMD, Intel, NVIDIA, or Microsoft.

---

## What Makes Redline Different

Standard 8 GB VRAM builds quickly overflow Windows' ~6.8–7.0 GB D3D12 budget on RDNA 2 cards, triggering aggressive mip drops (`level=4`), stutter, and low frame rates. **Redline** targets the root memory and scheduling bottlenecks without lowering `texture_detail=full`.

### Verified RX 6600 (8 GB VRAM, RDNA 2) Benchmarks

Tested at `1920×1080`, `series-s` profile, `texture_detail=full`, `StreamBudget=2000 MiB`, Windows 11 x64:

| Metric | Initial Baseline (`vodka-rdna` defaults) | **Redline `v0.1.2` – `v0.3.1`** | Improvement |
| :--- | :---: | :---: | :---: |
| **`AliasPool` VRAM** | `1,433 MB` | **`481 MB`** | **`−952 MB` (`−66%`)** |
| **`RayTracing` Pool VRAM** | `692 MB` peak *(avg `542 MB`, `v0.1.1`)* | **`314–439 MB`** *(balanced; `304–416 MB` in steady run)* | **`−253` to `−378 MB` vs peak** |
| **Peak / Avg In-Game VRAM** | `8,107 / 7,500 MB` *(over `7,041 MB` budget)* | **`6,458–6,701 MB`** *(balanced, `budget 6,972–7,049 MB`)* | **Fits cleanly inside OS budget** |
| **Streaming Pressure** | `level=4` *(near mips dropped)* | **`level=0`** *(steady drive, `no_room=0`)* | **Full near-texture detail** |
| **Base Frame Time / FPS** | `47.3 ms` *(~21.1 FPS)* | **`30.4 ms` median (`32.9 FPS` real)** | **`+56%` real FPS** |
| **Frame Generation** | FSR `2x` *(~66 MB FG VRAM)* | **XeSS `2x` avg `60.9` / max `68.6 FPS`; `3x` up to `96.2 FPS`** | **`0` stutters >100 ms in steady state** |
| **Stability** | `0` crashes | **`0` crashes · `0 ERROR` · `0 OVERLAY_WARN` · `0 HITCH`** | **Clean (`fd93a58` verified)** |

### Key RDNA 2 / RDNA 3 (8 GB) Tuning Changes

- **RDNA 3 (`RX 7600`, 8 GB) Tight-Budget Defaults:** Extends `LARP_ALIAS_TILED_AMD`, `LARP_ALIAS_OVERLAP_LIMIT=0`, `LARP_SMART_TRIM`, and `LARP_VIEW_RESIDENCY` auto defaults to `host_is_rdna2_or_3()`. (RDNA 2 RT build cap `4` / `LARP_RT_STAGE_POST_BUILD` remains RDNA 2-specific.)
- **Prebuilt BLAS Compaction on RDNA 2/3 (`LARP_RT_COMPACT_PREBUILT=1` default, RDNA 4 OFF):** Adapts prebuilt static BLAS compaction from `JCLDEVER/vodka-radeon` (`1d572cb`) and `ka1qux`'s Clancy (`0d66ded8f507`), cutting `RayTracing` pool VRAM by **`253–378 MB`** vs the `v0.1.1` `692 MB` peak on RX 6600. Strictly disabled by default on RDNA 4 (`RX 9000`) and Wine. Includes deferred GPU lease retirement (`crate::host::retire`) and in-flight duplicate-copy prevention (`s.compactable = false` with restore on unsubmitted list drop).
- **Faster Empty Card Heap Trim Under Pressure:** Lowers empty card heap idle threshold from `1000 → 250 ms` and trim sweep interval from `1000 → 250 ms` while `used > budget`, keeping up to `4` empty heaps per pass (list buffer `1000 ms` floor preserved), and reports `streamed_free_mb` / `heaps_free_mb` in `card memory summary`.
- **Zero Shader Cache Rebuild:** None of the `v0.1.2` engine patches touch `crates/larp-shader` or `DxcCache` keys.
- **Tiled Alias Pool on AMD RDNA 2/3 Windows (`LARP_ALIAS_TILED_AMD=1` default):** Enables 64 KiB reserved/tiled aliasing on Tier 2+ AMD Windows adapters, dropping `AliasPool` from `660 MB → 481 MB` with clean shoreline and shadow rendering (`0` to revert to placed heaps).
- **Alias Overlap Limit Disabled on Tight RDNA 2/3 Budgets (`LARP_ALIAS_OVERLAP_LIMIT=0` default):** Cuts `AliasPool` from `1,433 MB → 660 MB` on 8 GB RDNA 2/3 cards.
- **Smart Trim & View Residency Defaults:** Automatically enabled on RDNA 2 + tight-budget GPUs (`< 10 GiB` cards also start `BLOCK_STREAMING` at 64 MiB instead of 128 MiB via `LARP_TEX_BLOCK_MB`).
- **Ray Tracing Build Cap & Staging (`LARP_RT_STAGE_POST_BUILD=1`):** Caps concurrent RT builds at `4` on RDNA 2 to reduce frame spikes.
- **Descriptor Reader Bounded Yield (`LARP_DESC_READ_YIELD=1`):** Reduces CPU busy-spin contention before parking.
- **Headroom & FG Burst Protection (`LARP_CARD_HEADROOM_MB`):** Protects near-mip residency during frame-generation bursts.
- **Optional 1080p Single UI Plane (`LARP_1080P_UI_PLANE=0`):** Opt-in mode to save ~64 MiB at 1080p output.
- **Experimental Native 16-Bit Shader ALU (`LARP_F16_ALU=1`, default `0`):** Opt-in SM 6.2 `half` narrowing and ALU emission with `amd_strict_fp` preserved. Default remains **`0`** because the first-run cold compile takes ~22 minutes and default `0` achieved the best measured frame times (`30.0 ms` / `96.2 FPS` shown with XeSS `3x`).

---

## Redesigned Redline In-Game Overlay

Built in obsidian (`#0C0F14` / `#131720` / `#161B26`) and racing crimson (`#FF3B30` / `#E11D48`) with zero impact on shader caches:

- **F10 Settings Menu:** Modern **left vertical category rail**, rounded **`#161B26` card groups**, compact `REDLINE` header wordmark with a live **`RDNA 2 · FPS · GB`** status badge, footer shortcut strip (`F10 Menü · F9 Perf · F11 FG`), and zero-cost D3D12 **~165 ms ease-out fade + slide** open/close animation with `dt`-clamped active-tab indicator glides.
- **F9 Performance Panel:** Compact frosted obsidian rounded card with a **3 px `#FF3B30` left accent rail**, subtle top/left hairline highlight, automatic **`v0.3.1` version pill** (derived from build metadata), **live heat-ramped VRAM bar** with `used / budget GB · L<level>` readout, smoother gradient **`#FF3B30`→amber frametime sparkline**, and cleanly aligned `real FPS` / `1% low` badges.
- **Startup Corner Toast:** Minimal 2.5-second corner notification displaying live runtime flags (e.g. `REDLINE · RDNA 2 · Tiled Alias ON · F10 Ayarlar`) with smooth fade-in/out.

---

## Quick Start

1. **Update your AMD Adrenalin driver** to a current release.
2. **Download** `Redline-v0.3.1-win64.zip` and `SHA256SUMS.txt` from the [v0.3.1 Release](https://github.com/xSavunBeyHD/redline/releases/tag/v0.3.1).
3. **Verify the checksum** (PowerShell):
   ```powershell
   Get-FileHash -Algorithm SHA256 .\Redline-v0.3.1-win64.zip
   Get-Content .\SHA256SUMS.txt
   ```
4. **Extract** to a standalone folder outside your game directory (e.g. `D:\Redline`).
5. **Launch with Redline Launcher (recommended GUI):**
   Run **`redline-launcher.exe`** directly from the extracted folder.
   - Auto-detects the sibling **`redline.exe`** on first launch.
   - Deep matte obsidian + crimson left-rail UI: **Play**, **Graphics**, **Display & Input**, **Mods**, **Saves**, and **System**.
   - Live **VRAM heat bar**, quick quality presets, active RDNA 2 engine tuning badges, native mod toggles, save backups/imports, and filterable live logs.
   - **Instant-Play:** Launches `redline.exe` immediately without blocking on upstream shader checks once your local `shader-replace\` folder is populated.
   - Built-in updater locked strictly to **`xSavunBeyHD/redline`** (default English + 13 locales).

6. **CLI alternative (`play-redline.ps1`):**
   ```powershell
   # Standard launch (auto-downloads D3D12 Agility SDK, FSR, and shaders on first run)
   powershell -ExecutionPolicy Bypass -File .\play-redline.ps1 -Game 'D:\Games\YourGameFolder'

   # Include Intel XeSS (recommended for XeSS 2x/3x Frame Generation on RX 6600)
   powershell -ExecutionPolicy Bypass -File .\play-redline.ps1 -Game 'D:\Games\YourGameFolder' -WithXeSS

   # Save a diagnostic log to logs\redline-<timestamp>.log
   powershell -ExecutionPolicy Bypass -File .\play-redline.ps1 -Diagnose
   ```
   > **Upstream HTTP 451 / Local Shader Note:** The upstream `skuza-oss/vodka` GitHub release hosting the pinned `v0.8.1` shader archive may return **HTTP 451 (Unavailable For Legal Reasons)**. Both `redline-launcher.exe` and `scripts\get-runtimes.ps1` are now **local-first**: if your existing `shader-replace\` folder passes SHA-256 verification (`shader-pack-manifest.json` or `scripts\shader-pack.sha256`), Redline continues without hitting the network. If you are installing fresh and have your own backup of the pinned `v0.8.1` `vodka-win64.zip` or extracted `shader-replace\` folder, set `LARP_SHADER_ARCHIVE_PATH` (or pass `-ShaderArchivePath` to `scripts\get-runtimes.ps1`). An optional HTTPS-only `LARP_SHADER_URL` (`-ShaderUrl`) override is also supported, and every file is strictly verified against the pinned `v0.8.1` SHA-256 hashes. `v0.9.0`'s shaders are intentionally avoided because they caused horizontal 16×16 shadow stripes on AMD RDNA 2. Subsequent launches remember your game path in `play-redline.txt` and keep saves/caches isolated in `data\` and `cache\`.

### Key Controls

| Key | Action |
| :---: | :--- |
| **`F10`** | Toggle Redline Settings overlay |
| **`F9`** | Cycle compact / full Performance overlay |
| **`F11`** | Dismiss active notice / toggle advisor hint |
| **`Esc`** | Close F10 Settings menu |

### Common `play-redline.ps1` Options

| Option | Default | Description |
| :--- | :---: | :--- |
| `-Game <path>` | *(prompted / remembered)* | Game folder containing `MicrosoftGame.config` or executable path |
| `-Console <series-s\|series-x>` | `series-s` | Console memory profile (`series-s` recommended for 8 GB VRAM) |
| `-Resolution <WxH>` | `1920x1080` | Output resolution |
| `-FrameRate <20..240>` | `60` | Frame rate cap |
| `-StreamBudget <MiB>` | `2000` | Streaming pool budget (`0` = auto) |
| `-CardBudget <MiB>` | `0` | Optional hard VRAM card budget cap |
| `-WithXeSS` | Off | Download Intel XeSS runtime for XeSS upscaling & frame generation |
| `-Diagnose` | Off | Enable D3D12 DRED breadcrumbs and write `logs\redline-*.log` |
| `-SkipRuntimeCheck` | Off | Skip runtime/shader verification checks |

### Useful Environment Overrides

| Variable | Default (RDNA 2/3, 8 GB) | Purpose |
| :--- | :---: | :--- |
| `LARP_ALIAS_TILED_AMD` | `1` *(auto)* | Set `0` to fall back to placed alias heaps if you see visual artifacts |
| `LARP_ALIAS_OVERLAP_LIMIT` | `0` *(auto)* | Set `1` to re-enable upstream overlap limiting |
| `LARP_RT_COMPACT_PREBUILT` | `1` *(auto, RDNA 4 off)* | Set `0` to disable prebuilt static BLAS compaction |
| `LARP_F16_ALU` | `0` | Set `1` to test experimental SM 6.2 native `half` shader math *(triggers cold shader recompile)* |
| `LARP_1080P_UI_PLANE` | `1` | Set `0` for opt-in single-plane 1080p UI (~64 MiB VRAM saved) |
| `LARP_CARD_HEADROOM_MB` | *(auto)* | Override VRAM target headroom in MiB |
| `LARP_OVERLAY_THEME` | `redline` | Override overlay palette preset |

---

## Build from Source

Requirements: Windows 10/11 x64, Rust MSVC toolchain (see `rust-toolchain.toml`), Visual Studio Build Tools (C++), and Windows Kits (`dxc.exe`).

```powershell
git clone https://github.com/xSavunBeyHD/redline.git
cd redline
powershell -ExecutionPolicy Bypass -File .\scripts\build-custom.ps1
```

`scripts\build-custom.ps1` compiles `larp` in release mode (`x86-64-v3`, fat LTO, single codegen unit), embeds `REDLINE-BUILD-ID`, runs `redline.exe` deployment to the target folder, and generates `play-redline.ps1`.

Run the overlay and key GPU unit tests:

```powershell
cargo test --locked -p larp-overlay
cargo test --locked -p larp-gpu --lib -- overlay:: poolheap:: cardmem::tests
```

---

## Legal, License & Credits

- **License:** Redline is free software licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**. See [LICENSE](LICENSE) and third-party notices in `licenses/` (in release archives) / `crates/larp-gpu/d3d12ma/` / `crates/larp-ultrawide/` / `third-party/`.
- **Upstream Attribution:**
  - Built directly upon [**VGLALALA/vodka-rdna**](https://github.com/VGLALALA/vodka-rdna) (AMD RDNA compatibility work & shader fixes).
  - Derived from [**skuza-oss/vodka**](https://github.com/skuza-oss/vodka) and the upstream `larp` Xbox Series compatibility runtime.
  - Prebuilt BLAS compaction (`LARP_RT_COMPACT_PREBUILT`) adapted from [**JCLDEVER/vodka-radeon**](https://github.com/JCLDEVER/vodka-radeon) (`1d572cb`) and `ka1qux`'s Clancy (`0d66ded8f507`) under GPL-3.0.
- **No Proprietary Content:** Release packages contain **zero** game assets, keys, saves, caches, logs, mods, `D3D12\`, `fsr\`, `xess\`, or `SDL3.dll` binaries. Runtime SDKs and shader replacements are fetched on demand from their original publishers by `scripts\get-runtimes.ps1`.
- Internal crate names and `LARP_*` environment variables are intentionally preserved for clean upstream merge compatibility.
