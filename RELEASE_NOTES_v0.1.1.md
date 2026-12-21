# Redline v0.1.1

**Redline `v0.1.1`** introduces the new **`Redline Launcher` (`redline-launcher.exe`)** — a dedicated obsidian + racing crimson desktop GUI paired with the `v0.1.0` AMD RDNA 2 / 8 GB VRAM runtime.

## Highlights

### New Redline Launcher (`redline-launcher.exe`)
- **Modern left-rail desktop UI** in matte obsidian (`#0C0F14` / `#131720` / `#161B26`) and racing crimson (`#FF3B30` / `#E11D48`), replacing the legacy top-tab layout.
- **Dedicated views:** `Play` (hardware summary + active RDNA 2 tuning badges + quick presets), `Graphics` (live VRAM heat bar + flat preset cards), `Display & Input`, `Mods`, `Saves`, and `System` (health checks, runtimes & filterable live logs).
- **Flat, modern `PLAY` split button** (`Play`, `Prepare & play`, `Prepare shaders only`, `Launch options`).
- **Default English (`en`) + 13 locales** with full `Redline` / `redline.exe` branding consistency.
- **Updater locked strictly to `xSavunBeyHD/redline`:** refuses upstream `VGLALALA/vodka-rdna` and `skuza-oss/vodka` builds so `redline.exe` can never be overwritten accidentally.

### Instant-Play & Stability Fixes
- **Instant-Play:** Skips blocking upstream shader sync checks on Play when a populated local `shader-replace\` folder already exists, launching `redline.exe` immediately.
- **Non-hanging `Stop`:** Adds chunk-level cancellation to upstream shader downloads (`5s` connect / `30s` timeout) plus a `5s` forced return-to-Ready timeout if a child process stalls after Stop.
- **Auto-detect sibling core:** Automatically selects `redline.exe` next to `redline-launcher.exe` on first launch.
- **Shortened rail label:** `System` / `Sistem` prevents truncation in narrow windows.

### All `v0.1.0` RX 6600 (8 GB) Engine Wins Intact
- **`AliasPool` VRAM:** `1,433 MB → 488 MB` (`−945 MB`, `−66%`) via auto RDNA 2 tiled alias pool + overlap limit tuning.
- **Peak / Avg VRAM:** `8,107 / 7,500 MB → 6,830 / 6,461–6,673 MB` (stays within OS budget with `texture_detail=full`).
- **Frame Generation:** `XeSS 3x` up to **`96.2 FPS` peak** (`73.4 FPS` avg), base frame time `33.5–36.0 ms` (best `30.0 ms`).
- **Redesigned in-game overlay:** Left-rail F10 menu with fade/slide animation, F9 VRAM heat bar & crimson frametime sparkline, and 2.5s startup toast.

## Download & Quick Start

1. Download **`Redline-v0.1.1-win64.zip`** and **`SHA256SUMS.txt`** below.
2. Verify the SHA-256 hash:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\Redline-v0.1.1-win64.zip
   Get-Content .\SHA256SUMS.txt
   ```
3. Extract to a standalone folder outside your game directory (e.g. `D:\Redline`).
4. Run **`redline-launcher.exe`** (GUI) or use `.\play-redline.ps1 -Game 'D:\Games\YourGameFolder'` (CLI).

## Credits & Legal Notice

- Licensed under **GPL-3.0-or-later**. See `LICENSE` and `licenses/`.
- Forked from [**VGLALALA/vodka-rdna**](https://github.com/VGLALALA/vodka-rdna) and derived from [**skuza-oss/vodka**](https://github.com/skuza-oss/vodka).
- **No game files, encryption keys, saves, shader packs, or proprietary SDK binaries are included** in this release.

Community benchmarks on RX 6600 / RX 6600 XT / RX 7600 / RX 6700 XT / RX 6800 are welcome in Issues!
