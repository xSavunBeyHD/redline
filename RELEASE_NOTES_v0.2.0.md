# Redline v0.2.0

A major performance, stability, and launcher UX release tuned for **AMD RDNA 2 / RDNA 3 (8 GB VRAM, 16 GB system RAM)** systems.

> **Important:** Redline contains **zero** game files, keys, SDK binaries, saves, logs, or third-party `.dxil`/`.dll` shader packs.

---

## Highlights

### Performance & 8 GB VRAM / 16 GB RAM Tuning
- **Thin LTO PGO release build** (`scripts/build-custom.ps1 -PgoProfile`, default `thin LTO` / `cgu=16`):
  - **21.4 → 27.7 FPS median** (**35.26 FPS avg**) measured on **Radeon RX 6600 (8 GB) + i5-14400F** (`46.7 → 36.0 ms` frame time).
  - **`prep_ms` −39.5%** (`4.3 → 2.6 ms`).
  - **`no_room` 1,091 → 4** with locked **`level=0`** VRAM pressure and **`0 ERROR`**.
- **`LARP_SPARE_TRIM=1` (default ON):** Releases idle 128 MiB spare card heaps after 5 s (1 s under pressure) and trims upload/readback spares on `<=16 GiB` RAM systems.
- **`LARP_RT_COUNTS=card` + `LARP_RT_TRIM_LIVE=1` (default ON):** Moves ray-tracing build counters into VRAM outside diagnostics and retires stale 2 MiB live BLAS slabs after 1 s idle.
- **`LARP_FRAME_PACING=1` (default ON):** Adaptive smooth frame pacing remains enabled by default (`LARP_FRAME_PACING=0` to opt out).

### Visual Quality & Stability
- **`LARP_D16_BIAS=1` (default ON):** Scales `D3D12_RASTERIZER_DESC::DepthBias` by 256 when the title's 16-bit depth-stencil format (`118`) is hosted as `D24_UNORM_S8_UINT`, fixing far/headlight shadow flicker (`LARP_D16_BIAS=0` to opt out; pass `LARP_WARM_MANIFEST=0` when A/B testing on a warm cache).
- **`LARP_RESOLVE_CHECK=1` (default ON):** Safely skips invalid MSAA resolves rejected by D3D12.
- **Experimental `LARP_FSR4_MODEL` (`auto`, `int8`, `int8-rdna2`, `lite`):** Optional FSR 4 model selector exposed in the F10 menu and launcher UI. Requires a user-supplied `amd_fidelityfx_upscaler_dx12.dll` **4.1.2**; safely falls back to the runtime default on shipped FidelityFX SDK **2.4.0** with zero crashes or warnings.
- **Built-in guarded `.interface` plumbing (`fb6c222`):** Enables future self-contained open-source shader replacements without bundling external `.dxil` files.

### Launcher UX
- **One-click Windows Large Pages (`SeLockMemoryPrivilege`) helper:** New row under *System → Status → PC recommendations* detects `SeLockMemoryPrivilege` (including UAC-filtered Administrator tokens) and grants it via self-elevated Win32 LSA APIs (`LsaOpenPolicy` + `LsaAddAccountRights`) with zero temporary files.
- **Default Winter (New Year) Theme:** Opens with a refined obsidian + ice-white + racing-crimson + subtle gold winter theme and lightweight pure-CSS snowfall (`pointer-events: none`, automatically paused under `prefers-reduced-motion: reduce`).
- **One-click Revert Banner:** Slim TR/EN top bar lets you switch back to **Classic Redline** in one click or dismiss the banner permanently.
- **Waving Turkish Flag Badge:** Subtle inline SVG + CSS waving flag next to `xSavunBeyHD/redline` (`title="Made in Türkiye"`, `prefers-reduced-motion` compliant).

---

## Attributions (GPL-3.0-or-later)

Redline builds upon the open-source GPL-3.0-or-later community work of:
- [`VGLALALA/vodka-rdna`](https://github.com/VGLALALA/vodka-rdna) — base RDNA fork & Redline foundation
- [`ka1qux/clancy-larp`](https://github.com/ka1qux/clancy-larp) (`v2.0.1`) — `LARP_SPARE_TRIM`, `LARP_RESOLVE_CHECK`, `LARP_RT_COUNTS=card`, `LARP_RT_TRIM_LIVE`, and `LARP_FSR4_MODEL`
- [`larp-more-better/larp-more-better`](https://github.com/larp-more-better/larp-more-better) (`v0.8.1`) — `LARP_D16_BIAS` and Windows Large Pages (`SeLockMemoryPrivilege`) helper
- `skuza-oss/vodka` — upstream base runtime and performance/stability patches
- `JCLDEVER/vodka-radeon` — Radeon LLVM PGO workflow reference
- `@MiB119` — smooth frame pacing reference (`#2566`)

> Note: `LARP_FENCE_GPU_ORDER` / 4-row texture detiling from `TrinityForever15/larp-amd-rdna2` was intentionally skipped because that upstream repository is currently unavailable (HTTP 451).

---

## Verification

- Verify `Redline-v0.2.0-win64.zip` against `SHA256SUMS.txt`:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\Redline-v0.2.0-win64.zip
  ```
- Confirm `redline.exe` and `redline-launcher.exe` share the same embedded Build ID and `REDLINE_VERSION=v0.2.0`.
- Clean-archive audit: **0** `.dxil` files, **0** game dumps/keys/SDK binaries/logs/saves.
