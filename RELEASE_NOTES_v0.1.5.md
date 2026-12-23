# Redline v0.1.5

**Redline `v0.1.5`** introduces the **Redline Shader Bundle System** with automatic clean-install setup (resolving the upstream HTTP 451 / DMCA takedown for fresh installs), **strict SHA-256 verification and overwrite protection**, an **automatic `v0.9.0` zebra-shadow filter on AMD Windows**, and a **UTF-8 BOM manifest fix** so `System → Components` accurately reports `Verified`.

> **No `.dxil` Binaries in Repo or Release Zip:** This release package contains **zero** game files, encryption keys, saves, caches, logs, `.dxil` shader binaries, or proprietary SDK binaries. `DxcCache` and `crates/larp-shader` remain untouched.

---

## Highlights & Changes Since `v0.1.4`

### Redline Shader Bundle System & Zero-Click Setup
- **Independent Shader Bundle Format (`redline-shader-bundle.json`, `schemaVersion: 1`):** Supports both `.zip` bundles and folder bundles with full per-file SHA-256 verification and clear missing/corrupt file diagnostics.
- **Temporary SHA-256-Pinned Bundle Endpoint:** Fresh installs automatically download and verify the clean `v0.8.1` shader bundle (`163` files, `SHA-256: 53ebc1e0661a23d808340e7be4eed59594fd27a3eb0573e0a68eb7c3fe49c2b7`) so new users no longer hit HTTP 451 errors.
- **Local-First & Offline Friendly:**
  - Verified existing `shader-replace/` folders launch immediately with zero network requests.
  - Auto-discovers local `shader-bundle.zip`, `shader-bundles/*.zip`, or `redline-shader-bundle.json` placed beside `redline.exe`.
  - Still supports `LARP_SHADER_ARCHIVE_PATH` (`-ShaderArchivePath`) and HTTPS-only `LARP_SHADER_URL` (`-ShaderUrl`) overrides.
- **Overwrite Protection:** Prevents uncontrolled automatic overwrites of an already-verified `shader-replace/` installation when a different bundle version is detected (use explicit **Import** in Launcher or `-ForceShaderReplace` in CLI to switch versions).
- **Easier Launcher Import:** `System → Components → Import` now accepts both `.zip` bundles and `redline-shader-bundle.json`, with updated clear descriptions.
- **Bundle Helper Script:** Added `scripts/make-shader-bundle.ps1` to create verified `shader-bundle.zip` archives from any clean local `shader-replace/` folder.

### `v0.9.0` Zebra-Shadow Protection on AMD Windows
- Automatically skips `6f225b641c5b0708.compute` and any unmatched `v0.9.0` variants of `b1eb5db361c10621.compute` / `c07823591d4c66c0.compute` on AMD Windows (verified via `blake3`), safely falling back to the translator output instead of rendering 16×16 horizontal shadow stripes (`LARP_SHADOW_REPLACE_FILTER=0` disables).

### Bug Fixes
- **UTF-8 BOM Manifest Fix:** Stripped leading UTF-8 BOM (`0xEF 0xBB 0xBF`) when reading `shader-pack-manifest.json` and `redline-shader-bundle.json` in `redline-launcher.exe`, and switched `scripts/get-runtimes.ps1` manifest writes to BOM-free ASCII. This fixes the false `98 SHA-256 mismatch` warning in `System → Components`.
- **`get-runtimes.ps1` Zip Bundle Fix:** Added full `redline-shader-bundle.json`-inside-`.zip` verification and Windows PowerShell 5.1 compatibility.

---

## Download & Quick Start

1. Download **`Redline-v0.1.5-win64.zip`** and **`SHA256SUMS.txt`** below.
2. Verify the SHA-256 hash (PowerShell):
   ```powershell
   Get-FileHash -Algorithm SHA256 .\Redline-v0.1.5-win64.zip
   Get-Content .\SHA256SUMS.txt
   ```
3. Extract to a standalone folder outside your game directory (e.g. `D:\Redline`).
4. Run **`redline-launcher.exe`** (GUI, paired `REDLINE-BUILD-ID` with `redline.exe`) or use `.\play-redline.ps1 -Game 'D:\Games\YourGameFolder'` (CLI).

---

## Credits & Legal Notice

- Licensed under **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**. See `LICENSE` and `licenses/`.
- Forked from [**VGLALALA/vodka-rdna**](https://github.com/VGLALALA/vodka-rdna) and derived from [**skuza-oss/vodka**](https://github.com/skuza-oss/vodka).
- Prebuilt BLAS compaction (`LARP_RT_COMPACT_PREBUILT`) adapted from [**JCLDEVER/vodka-radeon**](https://github.com/JCLDEVER/vodka-radeon) (`1d572cb`) and `ka1qux`'s Clancy (`0d66ded8f507`) under GPL-3.0.
- **No game files, encryption keys, saves, caches, logs, `.dxil` shader binaries, or proprietary SDK binaries are included** in this release.
