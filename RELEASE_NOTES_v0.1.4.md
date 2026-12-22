# Redline v0.1.4

**Redline `v0.1.4`** brings **adaptive frame pacing (on by default)**, **isolated 8 MiB Ray Tracing card heaps + tighter `<10 GiB` card slab sizing** (dramatically reducing free VRAM fragmentation on 8 GB GPUs), **hybrid CPU worker sizing**, **FPS-I3 hot-path GPU fixes**, a **refined F9 obsidian-crimson performance overlay**, optional **LLVM PGO build tooling**, and **local-first shader verification with clean HTTP 451 handling**.

> **Zero Shader Cache Rebuild:** `v0.1.4` keeps `scripts/shader-pack.sha256` pinned strictly to clean **`v0.8.1`**, and does **not** touch `DxcCache` or `crates/larp-shader`.

---

## Highlights & Changes Since `v0.1.3`

### Frame Pacing & GPU/CPU Hot Paths
- **Adaptive Frame Pacing Enabled by Default (`LARP_FRAME_PACING=1`, `#2566` + `8c2ae10c07`):** Adds `framepace.rs` with loading-gap reset to smooth out XeFG/frame-time delivery spikes (set `LARP_FRAME_PACING=0` to disable).
- **FPS-I3 Hot-Path Fixes (`6011c88c76`):** Ports compatible off-lock GPU drops, wake-boost, and `heapfeed`/`rt`/`shadow` overhead reductions (`watch.rs`, `shadow.rs`, `host.rs`, `heapfeed.rs`).
- **Hybrid CPU Worker Sizing (`#4905`):** Sizes unbound GPU workers appropriately on hybrid P+E core CPUs (e.g. Intel 14th Gen).
- **Ray Tracing Hang/Prefix Fix (`#4979`):** Zeroes the post-build RT staging prefix from a permanent upload buffer for improved RDNA stability.

### 8 GB VRAM Fragmentation & Heap Efficiency
- **Isolated `Kind::CardRt` Lane + Smaller `<10 GiB` Card Heaps:** Separates `Pool::RayTracing` card allocations into a dedicated `Kind::CardRt` lane (default **8 MiB** on `<10 GiB` GPUs, override via `LARP_RT_CARD_HEAP_MB`) and reduces `SMALL_CARD_HEAP` from **64 MiB → 32 MiB** on `<10 GiB` cards (override via `LARP_CARD_HEAP_MB`), with per-kind free stats (`card_free_mb`, `tiles_free_mb`, `geom_free_mb`, `rt_free_mb`) in `card memory summary`.
- **Verified on RX 6600 (8 GB):** Reduced idle `heaps_free_mb` fragmentation from `~1,200 MB` down to `120–330 MB` (`card_free_mb=1–24 MB`, `rt_free_mb=66–154 MB`, `card_mb <= 6,804 / 6,888 MB`, `0 ERROR`).

### Refined F9 Performance Overlay
- Frosted obsidian-crimson card with 1 px top/left highlight hairline and automatic **version pill** (`v0.1.4`, read from git/Cargo build metadata).
- Cleaner large FPS typography alongside aligned **`real FPS`** and **`1% low`** badges.
- Smoother gradient frametime sparkline (crimson → amber) and live **`used / budget GB · L<level>`** VRAM readout above the heat bar.

### Build Tooling (Opt-In)
- Added optional `-PgoGenerate`, `-PgoMerge`, `-PgoMergeOnly`, and `-PgoProfile` flags to `scripts/build-custom.ps1` (plus `llvm_profile_write_file()` flush before `TerminateProcess` under `--cfg pgo_generate`). Standard release builds remain **PGO off** by default.

---

## Important: Upstream HTTP 451 & Local `shader-replace/` Usage

Upstream `skuza-oss/vodka` GitHub releases currently return **`HTTP 451 Unavailable For Legal Reasons`**. Redline `v0.1.4` fixes the launcher & runtime script so you are no longer blocked if you already have shaders or a local backup:

- **Fixed `"Downloading Downloading"` duplicate text** in both `redline-launcher.exe` and progress reporting.
- **Local-first verification:** If your existing `shader-replace/*.dxil` folder passes SHA-256 verification against `shader-pack-manifest.json` or `scripts/shader-pack.sha256`, Redline skips the network download and launches immediately.
- **Use your own backup (`LARP_SHADER_ARCHIVE_PATH` / `-ShaderArchivePath`):** Point `LARP_SHADER_ARCHIVE_PATH` to your own `v0.8.1` `vodka-win64.zip` backup (`SHA-256: e12bd35aa927ef22825e6ae130b85f83de66baf06bf6e869c755f0d3662de040`) or extracted `shader-replace/` folder; Redline strictly verifies all SHA-256 hashes before installing.
- **Optional HTTPS override (`LARP_SHADER_URL` / `-ShaderUrl`):** Accepts an `https://` override URL (still strictly verified against the pinned `v0.8.1` SHA-256). No unverified third-party mirror is configured by default.
- **Clear HTTP 451 error message:** Replaces raw HTTP errors with actionable guidance pointing to your local `shader-replace/` folder or `LARP_SHADER_ARCHIVE_PATH`.
- **Keep `v0.8.1` shaders:** Do **not** replace them with `v0.9.0` shaders, which cause 16×16 horizontal shadow stripes on AMD RDNA 2.

---

## Download & Quick Start

1. Download **`Redline-v0.1.4-win64.zip`** and **`SHA256SUMS.txt`** below.
2. Verify the SHA-256 hash (PowerShell):
   ```powershell
   Get-FileHash -Algorithm SHA256 .\Redline-v0.1.4-win64.zip
   Get-Content .\SHA256SUMS.txt
   ```
3. Extract to a standalone folder outside your game directory (e.g. `D:\Redline`).
4. Run **`redline-launcher.exe`** (GUI, paired `REDLINE-BUILD-ID` with `redline.exe`) or use `.\play-redline.ps1 -Game 'D:\Games\YourGameFolder'` (CLI).

---

## Credits & Legal Notice

- Licensed under **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**. See `LICENSE` and `licenses/`.
- Forked from [**VGLALALA/vodka-rdna**](https://github.com/VGLALALA/vodka-rdna) and derived from [**skuza-oss/vodka**](https://github.com/skuza-oss/vodka) (adaptive frame pacing `#2566` / `8c2ae10c07`, hybrid CPU workers `#4905`, RT staging prefix fix `#4979`, FPS-I3 hot-path fixes `6011c88c76`).
- Prebuilt BLAS compaction (`LARP_RT_COMPACT_PREBUILT`) adapted from [**JCLDEVER/vodka-radeon**](https://github.com/JCLDEVER/vodka-radeon) (`1d572cb`) and `ka1qux`'s Clancy (`0d66ded8f507`) under GPL-3.0.
- **No game files, encryption keys, saves, caches, logs, shader packs, or proprietary SDK binaries are included** in this release.
