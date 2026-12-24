# Redline v0.2.1

A focused clarity, 8 GB / 10 GB VRAM, and stability update built on top of `v0.2.0` (**zero shader rebuild required**; `DxcCache` and `crates/larp-shader` untouched).

> **Important:** Redline contains **zero** game files, keys, SDK binaries, saves, logs, or third-party `.dxil`/`.dll` shader packs.

---

## Highlights

### NEW — Redline Clarity (Optional Sharpening Filter)
- Original 4-stage zero-VRAM compute shader (`Mode::Redline = 3`, reuses the existing 4-uint `Params` root signature and HDR `to_work`/`from_work` pipeline):
  1. Hue-preserving isolated single-pixel RT firefly suppression.
  2. 4-direction anisotropic edge coherence (`edge_conf ∈ [0.25, 1.0]`).
  3. Cross + `0.25 × diagonal` 3×3 sharpening with analytical RCAS anti-ringing lobe bounds.
  4. Register-only local micro-contrast strictly clamped to `[mn3x3, mx3x3]` (zero halo, zero highlight blowup).
- Works with **DLSS, XeSS, and FSR** (bypasses FSR's built-in RCAS cleanly).
- **Default remains `RCAS`.** Opt in live via **F10 → Graphics → Sharpening filter → Redline Clarity**, in the launcher, or via `LARP_SHARPENER=redline`.

### Verified RX 6600 (8 GB) Performance (`i5-14400F`, 16 GB RAM, `thin LTO` PGO)
- **Median FPS:** `27.7 → 30.90 FPS` (`36.0 → 32.4 ms`, **+11.6%**) — **35.57 avg / 60.00 max**
- **Present p99:** `49.3 → 39.0 ms` (**−10.3 ms / −20.9%**)
- **`prep_ms`:** `2.6 → 2.30 ms`
- **VRAM / RAM:** `6,599 / 6,965 MB` locked at **`level=0`** (`refused=0`), system RAM `4.2–7.0 GB`, **`0 ERROR`**

### Batch 1 — 8 GB / 10 GB VRAM, Bind Lock & RX 7000 Stability
- **`8.5 GiB` tight-VRAM threshold** (`victory-bogdy v3.1.1` reference): keeps true 8 GB cards in tight mode while preventing **RX 6700M (`10,194 MiB`)** from being misclassified as `<10 GiB`. Override: `LARP_TIGHT_BUDGET=0|1`.
- **`LARP_BIND_LOCK` (default ON):** serializes layer `SetPipelineState` calls across threads (`NitricAcidDev/Omega-VI` `52e998f9`).
- **`LARP_HEAP_KEEP` (default ON):** retains one empty placed heap for 120 s after quick remake (<30 s) to eliminate ~100 ms 8 GB heap-churn hitches (`ka1qux/clancy-larp` `adb0767d`/`5bff3181`/`568452ce`).
- **`LARP_MESH_CONSERVATIVE`:** disables conservative rasterization on mesh program `38ad582f523fd7cf` on Windows RDNA 3 to prevent hanging-cable driver hangs (`ka1qux/clancy-larp` `7f5937ea`).

### Batch 2 & 3 — `recompdev/tequila v0.6.0` Clean Ports (Zero `DxcCache` Impact)
- **Low-RAM protection (`4d38365e`, `2fa71e6d`):** stops elastic streaming budget growth when available RAM `< 1.5 GiB`, and destroys at most one PC spare heap per sweep on pure low-RAM triggers.
- **HDR refusal SDR fallback (`88578030`):** retries `SetColorSpace1` once, falls back cleanly to SDR via `title_display_info()` if the display refuses HDR10, and explains why in F10.
- **GPU keep-awake (`accf5105`, `cardawake.rs`):** lightweight compute keep-alive on dark/loading screens (`LARP_CARD_AWAKE=0|boost|load`).
- **Script crash guard (`39141592` + `d91f8815`, `script_guard.rs`):** recovers known older-save and mission null-object script accesses (`LARP_SCRIPT_GUARD=0` disables).
- **Realtime DirectStorage order (`9375e006`):** serves realtime (`class == 3`) queues strictly in submission order (`LARP_DSTORAGE_BARRIER_PRIO=0` restores byte-weighted order).

---

## Attributions (GPL-3.0-or-later)
- `VGLALALA/vodka-rdna` — base RDNA fork & Redline foundation
- `recompdev/tequila` (`v0.6.0`) — `4d38365e`, `2fa71e6d`, `88578030`, `accf5105`, `39141592`, `d91f8815`, `9375e006`
- `ka1qux/clancy-larp` (`v2.1.0-test.2`) — `adb0767d`, `5bff3181`, `568452ce`, `7f5937ea`
- `NitricAcidDev/Omega-VI` (`v3.1.0`) — `52e998f9`
- `victory-bogdy` (`v3.1.1`) — `8.5 GiB` VRAM threshold reference
- `larp-more-better` (`v0.8.1`), `skuza-oss/vodka`, `JCLDEVER/vodka-radeon`, `@MiB119`

---

## Verification
- Verify `Redline-v0.2.1-win64.zip` against `SHA256SUMS.txt`:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\Redline-v0.2.1-win64.zip
  ```
- Embedded Build ID matches between `redline.exe` and `redline-launcher.exe` (`REDLINE_VERSION=v0.2.1`, `CLEAN_CHECK=PASS`, **0** `.dxil`/`.dll`/game files).
