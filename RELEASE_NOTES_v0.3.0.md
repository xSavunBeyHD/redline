# Redline v0.3.0

A targeted real-FPS, frame pacing, DirectStorage, queue-submission, 8 GB VRAM heap, and compiler-stability update built on top of `v0.2.1` (**zero shader rebuild required**; `DxcCache` and `crates/larp-shader` untouched).

> **Important:** Redline contains **zero** game files, keys, SDK binaries, saves, logs, or third-party `.dxil`/`.dll` shader packs.

---

## Highlights

### 5 Core Runtime & 8 GB VRAM Optimizations
1. **High-resolution waitable timer frame pacing (`crates/larp-gpu/src/frame.rs`, `4e62136`):**
   - Uses thread-local Windows `CreateWaitableTimerExW(..., CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)` + `SetWaitableTimer` + `WaitForSingleObject` with a tightened **`250 µs`** spin tail (safe automatic fallback to `std::thread::sleep` + `1500 µs` spin margin if unavailable).
2. **DirectStorage reusable non-zeroed thread-local read buffer (`crates/larp-hle/src/modules/dstorage.rs`, `6cac331`):**
   - Replaces per-read `vec![0; size]` allocations in `read_source` with a safe RAII `SourceBytes` guard backed by a 4 MiB-capped thread-local `READ_BUF` (never re-zeroed between requests; oversized one-off reads use a temporary `Vec`).
3. **Adaptive spin-linger & Execute/Signal coalescing (`crates/larp-gpu/src/submitahead.rs`, `crates/larp-gpu/src/queue.rs`, `33b2734`):**
   - Adds a **`150 µs`** lock-free adaptive spin-linger during active bursts (within 1 ms of prior work) and coalesces consecutive independent `Work::Lists(Ahead)` submissions on the same queue/host queue plus trailing `Work::Signal` riders while preserving strict FIFO ordering and `done` accounting. Remains opt-in via `LARP_SUBMIT_AHEAD=1`.
4. **Tighter `<= 8.5 GiB` VRAM default `Card` / `CardRt` heaps (`crates/larp-gpu/src/heaps.rs`, `45ba967`):**
   - Automatically selects **`16 MiB` `Card`** / **`4 MiB` `CardRt`** heaps for `<= 8.5 GiB` (6–8 GB) GPUs, keeping `32 MiB / 8 MiB` for `8.5–12 GiB` and `128 MiB / 32 MiB` for `>= 12 GiB` (environment overrides `LARP_CARD_HEAP_MB` and `LARP_RT_CARD_HEAP_MB` preserved).
5. **Automatic precompile crash-poisoning guard (`crates/larp-gpu/src/pipeline/make.rs`, `7b482db`):**
   - Tracks in-flight driver PSO compilations in `precompile-inflight.log` and automatically quarantines unfinished keys into `precompile-poisoned.txt` on the next launch so driver compiler (`amdxc64`) crashes are skipped automatically (`LARP_POISON_GUARD=0` disables; `LARP_AMD_GLASS_PREPASS` untouched).

### Verified RX 6600 (8 GB) Benchmark (`i5-14400F`, 16 GB RAM, 1080p FSR 3.1 Quality, Series S, Frame Generation OFF)
- **Baseline `v0.2.1` (`c231b1e`):** `29.43` avg / `24.60` min / `32.50` max FPS (`34.17 ms` avg, `prep=5.47 ms`).
- **`v0.3.0` (`pgo=off`, default 0A):** **`33.33` avg / `29.40` min / `40.30` max FPS** (`30.21 ms` avg, **`+13.3%` avg FPS**, **`+19.5%` min FPS**).
- **`v0.3.0` final PGO-ON + Fat LTO + CGU=1:** **`prep=3.1–4.2 ms`**, **`dropped=0`**, **zero crashes**.

---

## Attributions (GPL-3.0-or-later)
- `PengVIn` (`0.3.2`, commit `d3d6687`, `GPL-3.0-or-later`) — architectural inspiration for high-res frame pacing, DirectStorage buffer reuse, submit-ahead linger/coalescing, and precompile crash-poisoning guard
- `VGLALALA/vodka-rdna` — base RDNA fork & Redline foundation
- `recompdev/tequila` (`v0.6.0`) — `4d38365e`, `2fa71e6d`, `88578030`, `accf5105`, `39141592`, `d91f8815`, `9375e006`
- `ka1qux/clancy-larp` (`v2.1.0-test.2`) — `adb0767d`, `5bff3181`, `568452ce`, `7f5937ea`
- `NitricAcidDev/Omega-VI` (`v3.1.0`) — `52e998f9`
- `victory-bogdy` (`v3.1.1`) — `8.5 GiB` VRAM threshold reference
- `larp-more-better` (`v0.8.1`), `skuza-oss/vodka`, `JCLDEVER/vodka-radeon`, `@MiB119`

---

## Verification
- Verify `Redline-v0.3.0-win64.zip` against `SHA256SUMS.txt`:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\Redline-v0.3.0-win64.zip
  ```
- Embedded Build ID matches between `redline.exe` and `redline-launcher.exe` (`REDLINE_VERSION=v0.3.0`, `CLEAN_CHECK=PASS`, **0** `.dxil`/game/cache/log files).
