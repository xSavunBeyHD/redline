# Redline v0.3.1

A launcher update on top of `v0.3.0` adding optional one-click **TrueKeys (`v0.4.4`, GPL-3.0)** installation and removal with pinned SHA-256 verification (**zero core or shader rebuild required**; `redline.exe`, `DxcCache`, and `crates/larp-shader` untouched).

> **Important:** Redline contains **zero** game files, keys, SDK binaries, saves, logs, or third-party `.dxil`/`.dll` shader packs (and **does not bundle** `truekeys.dll`).

---

## Highlights

### NEW — Optional TrueKeys Support in Launcher (`Mods` tab, `820030b`)
Addresses [#7](https://github.com/xSavunBeyHD/redline/issues/7) cleanly without bundling third-party binaries:
- **On-demand download & pinned SHA-256 verification** (`launcher/src-tauri/src/truekeys.rs`): downloads `FiveNine/truekeys` `v0.4.4` into `<runtime_root>/truekeys/` and verifies both the zip archive and all 4 extracted files (`truekeys-installer.exe`, `truekeys.dll`, `LICENSE.txt`, `THIRD-PARTY.txt`).
- **One-click Install / Reinstall / Uninstall** directly from the **Mods** page in `redline-launcher.exe`.
- **Automatic compatibility:** sets **`host_pad = keep`** in `truekeys.ini` so physical controllers stay active, and Redline's existing launcher guard (`apply_truekeys_compat`) automatically sets `LARP_MOUSE_RAW_THREAD=0` at launch.

### Core Runtime (unchanged from `v0.3.0`)
Includes all 5 `v0.3.0` optimizations (high-res waitable timer `250 µs` spin tail, DirectStorage reusable non-zeroed thread-local read buffer, adaptive spin-linger & Execute/Signal coalescing, tighter `<= 8.5 GiB` default `16 MiB / 4 MiB` heaps, and automatic `precompile-poisoned.txt` crash guard).

---

## Attributions (GPL-3.0-or-later)
- [`FiveNine/truekeys`](https://github.com/FiveNine/truekeys) (`v0.4.4`, `GPL-3.0`) — downloaded on demand by the user, never bundled
- `ka1qux/clancy-larp` — `nativekeys.rs` workflow reference
- `PengVIn` (`0.3.2`, commit `d3d6687`, `GPL-3.0-or-later`), `VGLALALA/vodka-rdna`, `recompdev/tequila`, `NitricAcidDev/Omega-VI`, `victory-bogdy`, `larp-more-better`, `skuza-oss/vodka`, `JCLDEVER/vodka-radeon`, `@MiB119`

---

## Verification
- Verify `Redline-v0.3.1-win64.zip` against `SHA256SUMS.txt`:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\Redline-v0.3.1-win64.zip
  ```
- Embedded Build ID matches between `redline.exe` and `redline-launcher.exe` (`CLEAN_CHECK=PASS`, **0** `.dxil`/game/cache/log/`truekeys.dll` files).
