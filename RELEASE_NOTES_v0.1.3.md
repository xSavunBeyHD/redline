# Redline v0.1.3 (Hotfix)

**Redline `v0.1.3`** is a focused hotfix that fixes the **horizontal 16×16 shadow/lighting zebra stripes** introduced when `get-runtimes.ps1` and `redline-launcher.exe` silently pulled `skuza-oss/vodka v0.9.0`'s updated `shader-replace\` pack earlier today (`2026-12-22 07:05Z`).

## What Was Fixed

### Root Cause
- Both `scripts/get-runtimes.ps1` and `redline-launcher.exe` previously pulled **`skuza-oss/vodka` `releases/latest`**.
- When upstream published `v0.9.0`, it updated 17 `shader-replace\*.dxil` files (including the 16×16 shadow-mask atlas shaders `b1eb5db361c10621` and `c07823591d4c66c0`) and added 2 new `.dxil` files (`0aa7934094794dbf`, `6f225b641c5b0708`), triggering alternating horizontal 16×16 bands across the entire 3D scene on AMD RDNA 2 cards.

### Fix
- **Pinned clean `v0.8.1` shader pack (SHA-256 verified):**
  - `scripts/get-runtimes.ps1`: replaced `LatestOgVodka = $true` with `PinnedOgVodka = $true` pointing strictly to `https://github.com/skuza-oss/vodka/releases/download/v0.8.1/vodka-win64.zip` (`SHA-256: e12bd35aa927ef22825e6ae130b85f83de66baf06bf6e869c755f0d3662de040`).
  - `launcher/src-tauri/src/runtimes.rs`: pinned `sync_latest_shaders` to the exact same `v0.8.1` tag and archive SHA-256.
- **No shader cache rebuild needed** if you already ran with `v0.8.1` shaders.
- **Existing users upgrading from `v0.1.2`:** Delete your `shader-replace\` folder once (and `shader-pack-manifest.json` if present) and run `redline-launcher.exe` or `play-redline.ps1` so the clean pinned `v0.8.1` pack is installed cleanly (removes the 2 extra `v0.9.0` `.dxil` files).
- **All `v0.1.2` RDNA 2 / RDNA 3 (8 GB) engine wins remain intact** (`AliasPool −952 MB`, `RayTracing −253 to −378 MB` via `LARP_RT_COMPACT_PREBUILT` with `fd93a58` lifetime fix, faster empty card heap trim).

### Paired Launcher & Runtime
- `redline.exe` and `redline-launcher.exe` are bumped to **`v0.1.3`** and built with matching `REDLINE-BUILD-ID`.

## Download & Quick Start

1. Download **`Redline-v0.1.3-win64.zip`** and **`SHA256SUMS.txt`** below.
2. Verify the SHA-256 hash:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\Redline-v0.1.3-win64.zip
   Get-Content .\SHA256SUMS.txt
   ```
3. Extract to a standalone folder outside your game directory (e.g. `D:\Redline`).
4. Run **`redline-launcher.exe`** (GUI) or use `.\play-redline.ps1 -Game 'D:\Games\YourGameFolder'` (CLI).

## Credits & Legal Notice

- Licensed under **GPL-3.0-or-later**. See `LICENSE` and `licenses/`.
- Forked from [**VGLALALA/vodka-rdna**](https://github.com/VGLALALA/vodka-rdna) and derived from [**skuza-oss/vodka**](https://github.com/skuza-oss/vodka).
- Prebuilt BLAS compaction adapted from [**JCLDEVER/vodka-radeon**](https://github.com/JCLDEVER/vodka-radeon) (`1d572cb`) and `ka1qux`'s Clancy (`0d66ded8f507`) under GPL-3.0.
- **No game files, encryption keys, saves, shader packs, or proprietary SDK binaries are included** in this release.
