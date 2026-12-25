# Redline v0.3.2

A targeted bug-fix update on top of `v0.3.1` (**zero shader rebuild required**; `DxcCache` and `crates/larp-shader` untouched).

> **Important:** Redline contains **zero** game files, keys, SDK binaries, saves, logs, or third-party `.dxil`/`.dll` shader packs (and **does not bundle** `truekeys.dll`).

---

## Fixes

### 1. XeSS `3X+` Frame Generation Pacing Feedback-Lock Fix (`crates/larp-gpu/src/xepacing.rs`)
- Previously, after a VRAM spike pushed frame time to ~45–50 ms, `ts_detour` fed the wall-clock ring `median` (which **included** the scheduler's own ~29 ms sleep) back into deadline spacing, locking `3X+` FG at ~20–23 real FPS even after rendering recovered to ~15 ms.
- Now tracks a 5-sample median of **unblocked render time** (`raw_period_ns - burst_block_ns`) and caps the effective deadline period against it, breaking the feedback loop immediately after a stall or VRAM spike.

### 2. Safe `2000 MiB` Auto Stream Budget for `<= 8.5 GiB` GPUs (`launcher/src-tauri/src/process/environment.rs`)
- When **Stream Budget** is left on auto (`null`) on `<= 8.5 GiB` VRAM cards (such as RX 6600 8 GB), the launcher now passes `--stream-budget 2000` instead of letting the automatic pool climb to `~3977 MiB` and overflow Windows' ~7 GB D3D12 budget during long sessions.
- Explicit user-configured values are always preserved.

### 3. TrueKeys Install / Uninstall Button Routing Fix (`launcher/src/main.ts`, [#8](https://github.com/xSavunBeyHD/redline/issues/8))
- Fixes the bug in `v0.3.1` where clicking **Install TrueKeys** or **Uninstall** on the **Mods** tab silently did nothing because both actions were mistakenly intercepted by `handleRdnaClick` instead of being forwarded to `runModAction`.

---

## Verification
- `cargo test -p larp-gpu xepacing`: **9/9 passed** (includes spike-recovery feedback-loop regression test).
- `cargo test stream_budget_tests`: **1/1 passed**.
- `pnpm build` (`tsc --noEmit && vite build`): **passed**.
- Verify `Redline-v0.3.2-win64.zip` against `SHA256SUMS.txt`:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\Redline-v0.3.2-win64.zip
  ```
- Embedded Build ID matches between `redline.exe` and `redline-launcher.exe` (`CLEAN_CHECK=PASS`, **0** `.dxil`/game/cache/log/`truekeys.dll` files).
