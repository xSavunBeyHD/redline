//! Opt-in `LARP_SUBMIT_AHEAD=1`: offloads the title's queue submissions and
//! subsequent queue `Signal`/`Wait` calls onto a dedicated layer thread
//! (`larp-submit-ahead`), preserving strict call order while letting the
//! title's `ExecuteCommandLists` return as soon as host-side command lists are
//! detached.
//!
//! Ported from LarpCity PR #5706 (`LARP_SUBMIT_AHEAD`, GPL-3.0-or-later) and
//! adapted to VODKA's queue (`VecDeque<Held>`, `WAITING_LEN` mirror,
//! `Releaser::Queue` pass accounting).
//!
//! What runs where:
//! - On the title's thread, at `ExecuteCommandLists`: what touches the title's
//!   lists (`crate::list::detach`, `detach_parts` from the first list cut at a
//!   memory-value wait, and frame-generation's note of an upscaler dispatch).
//!   The title may reset its lists immediately once the call returns: the
//!   detached host sides (`crate::list::Detached`: its `HostList`, upload
//!   memory and draw state) are owned by the queued call, exactly as with a
//!   submission a waiting queue holds (`Held::Run`, "the title may reset the
//!   list meanwhile").
//! - On `larp-submit-ahead`, in the order of the title's calls across all
//!   queues: submission preparation and host `ExecuteCommandLists`
//!   (`crate::queue::Ahead::run`), plus any queue `Signal` or `Wait` made while
//!   queued calls are still pending.
//!
//! Drain points ([`drain`]) where the title thread waits until every call
//! queued so far has executed: `PresentX`, final queue `Release`, blocking
//! `SetEventOnCompletion` with no event handle, and a null-queue
//! `ExecuteCommandLists`. (Upstream also drains on queue `Suspend`; this tree
//! has no queue suspend method, so there is no such drain point here.)
//! Fences still signal when their flights land after the worker submits them,
//! so title fence waits remain ordered.
//!
//! Lease lifetimes are thread-independent: [`keep_small`](crate::host)'s
//! `(lease, list)` holds and `Deferred::copies_held` travel with the
//! detached lists and are kept until the flight the worker's `execute_late`
//! starts lands, whichever thread started it. `cardzones::frame()` runs on
//! the title's present after the present drain, so no detached list can race
//! it.
//!
//! Disabled automatically when `LARP_GPU_TIMING` is enabled (no late flights).
//! Logs a periodic summary line alongside the frame line ([`line`]).

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Maximum queued calls before the title thread waits for room (counted).
const MOST_QUEUED: usize = 64;
/// Active burst window: if work arrived within this span, the worker lingers
/// briefly before parking on `GIVEN` to avoid kernel Condvar wake-up latency.
const LINGER_ACTIVE_WINDOW: Duration = Duration::from_millis(1);
/// Maximum adaptive spin-linger duration while waiting for the next queued call.
const LINGER_MAX: Duration = Duration::from_micros(150);
/// Spin iterations between atomic checks during linger.
const LINGER_SPIN_ITERS: u32 = 32;

/// Whether an opt-in switch value enables the feature (`1`, `on`, `true`).
fn opted_value(v: &str) -> bool {
    let v = v.trim();
    v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true")
}

/// Whether `LARP_SUBMIT_AHEAD=1` is active (opt-in, default off).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if !std::env::var("LARP_SUBMIT_AHEAD").is_ok_and(|v| opted_value(&v)) {
            return false;
        }
        if !crate::host::late() {
            tracing::warn!("submit ahead (LARP_SUBMIT_AHEAD): requires late submission, and LARP_GPU_TIMING is set; off");
            return false;
        }
        tracing::info!(
            "submit ahead (LARP_SUBMIT_AHEAD=1): title queue calls run in order on larp-submit-ahead; \
             ExecuteCommandLists returns once host lists are detached"
        );
        true
    })
}

/// A call queued for `larp-submit-ahead`.
enum Work {
    /// A detached title submission.
    Lists(crate::queue::Ahead),
    /// A queue `Signal` that may ride immediately behind a coalesced `Lists` batch.
    Signal { queue: usize, fence: crate::fence::FenceRef, value: u64 },
    /// A queue `Wait` (or test closure).
    Call(Box<dyn FnOnce() + Send>),
}

/// Pending calls in FIFO order, plus monotonic pushed/done counters.
struct Line {
    queue: VecDeque<(Work, Instant)>,
    pushed: u64,
    done: u64,
    sleeping: bool,
    waiters: u32,
}

static LINE: Mutex<Line> = Mutex::new(Line {
    queue: VecDeque::new(),
    pushed: 0,
    done: 0,
    sleeping: false,
    waiters: 0,
});
/// Signalled when work is pushed to [`LINE`].
static GIVEN: Condvar = Condvar::new();
/// Signalled when the worker completes work (wakes drains and full-queue waiters).
static RAN: Condvar = Condvar::new();
/// Lock-free mirror of [`Line::pushed`] and [`Line::done`] for [`busy`] (updated under [`LINE`]).
static PUSHED: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// True on the `larp-submit-ahead` worker thread.
    static WORKER: Cell<bool> = const { Cell::new(false) };
}

/// Whether the caller runs on the `larp-submit-ahead` worker thread.
pub(crate) fn on_worker() -> bool {
    WORKER.get()
}

fn lock() -> std::sync::MutexGuard<'static, Line> {
    LINE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether any queued calls have not yet finished running. False when off.
pub(crate) fn busy() -> bool {
    on() && PUSHED.load(SeqCst) != DONE.load(SeqCst)
}

/// Reason the title thread drained the worker ([`drain`]).
#[derive(Clone, Copy)]
pub(crate) enum Drain {
    Present = 0,
    Fence = 1,
    Release = 2,
    Other = 3,
}

// Per-interval telemetry counters.
const CALLS: usize = 0;
const LISTS: usize = 1;
const OTHER: usize = 2;
const TAKE_US: usize = 3;
const RUN_US: usize = 4;
const DELAY_US: usize = 5;
const DELAY_MOST_US: usize = 6;
const QUEUED_MOST: usize = 7;
const FULL: usize = 8;
const FULL_US: usize = 9;
const RUNS: usize = 10;
/// Drains that waited, and their microseconds, by [`Drain`] (2 slots each).
const DRAINS: usize = 11;
/// Runs begun more than [`LATE_US`] after enqueue.
const LATE: usize = DRAINS + 8;
/// Additional `Work::Lists` submissions coalesced into an earlier `Ahead`.
const COALESCED: usize = LATE + 1;
/// Trailing `Work::Signal` calls executed as riders behind a `Lists` batch.
const RODE_SIGNALS: usize = COALESCED + 1;
const N: usize = RODE_SIGNALS + 1;

/// Threshold (8 ms, half a 60 FPS frame) past which a queued run is counted late ([`LATE`]).
const LATE_US: u64 = 8_000;

static STATS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

fn add(i: usize, n: u64) {
    STATS[i].fetch_add(n, Relaxed);
}

/// Spawns `larp-submit-ahead` once; returns false if spawning failed (calls run inline).
fn started() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    *STARTED.get_or_init(|| match std::thread::Builder::new().name("larp-submit-ahead".into()).spawn(worker) {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!(error = %e, "submit ahead (LARP_SUBMIT_AHEAD): failed to spawn worker thread; running inline");
            false
        }
    })
}

/// Enqueues `work` in FIFO order behind previously queued calls.
fn push(work: Work) {
    if !started() {
        run(work);
        return;
    }
    let mut line = lock();
    if line.queue.len() >= MOST_QUEUED {
        let began = Instant::now();
        line.waiters += 1;
        while line.queue.len() >= MOST_QUEUED {
            line = RAN.wait(line).unwrap_or_else(|e| e.into_inner());
        }
        line.waiters -= 1;
        add(FULL, 1);
        add(FULL_US, began.elapsed().as_micros() as u64);
    }
    line.queue.push_back((work, Instant::now()));
    line.pushed += 1;
    PUSHED.store(line.pushed, SeqCst);
    STATS[QUEUED_MOST].fetch_max(line.queue.len() as u64, Relaxed);
    let wake = line.sleeping;
    drop(line);
    if wake {
        GIVEN.notify_one();
    }
}

/// Enqueues a detached title submission (taken starting at `began`).
pub(crate) fn push_lists(ahead: crate::queue::Ahead, began: Instant) {
    add(CALLS, 1);
    add(LISTS, ahead.lists() as u64);
    push(Work::Lists(ahead));
    add(TAKE_US, began.elapsed().as_micros() as u64);
}

/// Enqueues a queue `Signal` behind pending calls ([`busy`]).
pub(crate) fn push_signal(queue: usize, fence: crate::fence::FenceRef, value: u64) {
    add(OTHER, 1);
    push(Work::Signal { queue, fence, value });
}

/// Enqueues a queue `Wait` behind pending calls ([`busy`]).
pub(crate) fn push_call(call: impl FnOnce() + Send + 'static) {
    add(OTHER, 1);
    push(Work::Call(Box::new(call)));
}

/// Waits until every call enqueued before this point has run.
/// No-op on the worker thread itself or when the switch is off.
pub(crate) fn drain(why: Drain) {
    if !busy() || WORKER.get() {
        return;
    }
    wait_all(why);
}

fn wait_all(why: Drain) {
    let began = Instant::now();
    let mut line = lock();
    let target = line.pushed;
    if line.done >= target {
        return;
    }
    line.waiters += 1;
    while line.done < target {
        line = RAN.wait(line).unwrap_or_else(|e| e.into_inner());
    }
    line.waiters -= 1;
    drop(line);
    add(DRAINS + 2 * why as usize, 1);
    add(DRAINS + 2 * why as usize + 1, began.elapsed().as_micros() as u64);
}

fn run(work: Work) {
    match work {
        Work::Lists(ahead) => ahead.run(),
        Work::Signal { queue, fence, value } => crate::queue::run_queued_signal(queue, fence, value),
        Work::Call(call) => call(),
    }
}

/// One popped unit of work for `larp-submit-ahead`, possibly combining
/// consecutive independent `Lists` on the same queue and trailing `Signal`s.
struct Batch {
    first_at: Instant,
    /// Number of FIFO queue entries folded into this batch.
    items: u64,
    coalesced_lists: u64,
    rode_signals: u64,
    kind: BatchKind,
}

enum BatchKind {
    Lists {
        ahead: crate::queue::Ahead,
        signals: Vec<(usize, crate::fence::FenceRef, u64)>,
    },
    Signal {
        queue: usize,
        fence: crate::fence::FenceRef,
        value: u64,
    },
    Call(Box<dyn FnOnce() + Send>),
}

/// Pops the next batch in strict FIFO order.
///
/// Consecutive `Work::Lists(Ahead)` items targeting the same title queue and
/// host queue with no cut/fence `tail` are merged into one `Ahead`. Any
/// immediately following `Work::Signal` items ride right behind that `Ahead`
/// so they execute in exact FIFO order without re-acquiring `LINE` or
/// broadcasting intermediate notifications.
fn pop_batch(queue: &mut VecDeque<(Work, Instant)>) -> Option<Batch> {
    let (first, first_at) = queue.pop_front()?;
    match first {
        Work::Lists(mut ahead) => {
            let mut items = 1u64;
            let mut coalesced_lists = 0u64;
            while let Some((Work::Lists(next), _)) = queue.front() {
                if !ahead.can_coalesce(next) {
                    break;
                }
                let Some((Work::Lists(next), _)) = queue.pop_front() else {
                    unreachable!()
                };
                ahead.coalesce(next);
                items += 1;
                coalesced_lists += 1;
            }
            let mut signals = Vec::new();
            while matches!(queue.front(), Some((Work::Signal { .. }, _))) {
                let Some((Work::Signal { queue: q, fence, value }, _)) = queue.pop_front() else {
                    unreachable!()
                };
                signals.push((q, fence, value));
                items += 1;
            }
            let rode_signals = signals.len() as u64;
            Some(Batch {
                first_at,
                items,
                coalesced_lists,
                rode_signals,
                kind: BatchKind::Lists { ahead, signals },
            })
        }
        Work::Signal { queue, fence, value } => Some(Batch {
            first_at,
            items: 1,
            coalesced_lists: 0,
            rode_signals: 0,
            kind: BatchKind::Signal { queue, fence, value },
        }),
        Work::Call(call) => Some(Batch {
            first_at,
            items: 1,
            coalesced_lists: 0,
            rode_signals: 0,
            kind: BatchKind::Call(call),
        }),
    }
}

fn run_batch(kind: BatchKind) {
    match kind {
        BatchKind::Lists { ahead, signals } => {
            ahead.run();
            for (queue, fence, value) in signals {
                crate::queue::run_queued_signal(queue, fence, value);
            }
        }
        BatchKind::Signal { queue, fence, value } => {
            crate::queue::run_queued_signal(queue, fence, value);
        }
        BatchKind::Call(call) => call(),
    }
}

/// Briefly spins/yields when work was recently active so rapid consecutive
/// title submissions are picked up without paying kernel `Condvar` wake-up
/// latency.
fn linger_for_work(last_done: u64, last_active: Option<Instant>) {
    if PUSHED.load(Acquire) != last_done {
        return;
    }
    let Some(at) = last_active else {
        return;
    };
    if at.elapsed() >= LINGER_ACTIVE_WINDOW {
        return;
    }
    let until = Instant::now() + LINGER_MAX;
    let mut rounds = 0u32;
    while PUSHED.load(Acquire) == last_done {
        if Instant::now() >= until {
            break;
        }
        for _ in 0..LINGER_SPIN_ITERS {
            std::hint::spin_loop();
        }
        rounds += 1;
        if rounds.is_multiple_of(8) {
            std::thread::yield_now();
        }
    }
}

/// Worker loop for `larp-submit-ahead`: executes queued calls in strict FIFO order.
fn worker() {
    WORKER.set(true);
    crate::host::frame_thread();
    // Match the title's submit thread priority so queued submissions are not delayed behind bulk workers.
    // SAFETY: GetCurrentThread returns a valid pseudo-handle for this thread.
    unsafe {
        use windows::Win32::System::Threading::*;
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let mut last_done = 0u64;
    let mut last_active: Option<Instant> = None;
    loop {
        linger_for_work(last_done, last_active);
        let batch = {
            let mut line = lock();
            while line.queue.is_empty() {
                line.sleeping = true;
                line = GIVEN.wait(line).unwrap_or_else(|e| e.into_inner());
                line.sleeping = false;
            }
            let Some(batch) = pop_batch(&mut line.queue) else {
                continue;
            };
            batch
        };
        let delay = batch.first_at.elapsed().as_micros() as u64;
        add(RUNS, 1);
        add(DELAY_US, delay);
        if batch.coalesced_lists > 0 {
            add(COALESCED, batch.coalesced_lists);
        }
        if batch.rode_signals > 0 {
            add(RODE_SIGNALS, batch.rode_signals);
        }
        STATS[DELAY_MOST_US].fetch_max(delay, Relaxed);
        if delay > LATE_US {
            add(LATE, 1);
        }
        let items = batch.items;
        let began = Instant::now();
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_batch(batch.kind))).is_err() {
            // Mirror the title-thread FFI boundary where unwinding is impossible.
            tracing::error!("submit ahead (LARP_SUBMIT_AHEAD): a queued title call panicked on larp-submit-ahead; aborting");
            std::process::abort();
        }
        add(RUN_US, began.elapsed().as_micros() as u64);
        let wake_waiters = {
            let mut line = lock();
            line.done += items;
            last_done = line.done;
            DONE.store(line.done, SeqCst);
            line.waiters > 0
        };
        last_active = Some(Instant::now());
        if wake_waiters {
            RAN.notify_all();
        }
    }
}

/// Logs per-frame `LARP_SUBMIT_AHEAD` telemetry alongside the periodic frame line.
pub(crate) fn line(frames: f64) {
    if !on() || frames <= 0.0 {
        return;
    }
    let s: [u64; N] = std::array::from_fn(|i| STATS[i].swap(0, Relaxed));
    let per = |v: u64| v as f64 / frames;
    let ms = |us: u64| us as f64 / 1e3 / frames;
    let runs = s[RUNS].max(1);
    let drain = |d: Drain| (per(s[DRAINS + 2 * d as usize]), ms(s[DRAINS + 2 * d as usize + 1]));
    let (present, fence, release, other) =
        (drain(Drain::Present), drain(Drain::Fence), drain(Drain::Release), drain(Drain::Other));
    tracing::info!(
        "submit ahead (LARP_SUBMIT_AHEAD), a frame over {frames:.0} frames: {:.1} title submissions ({:.1} lists, \
         {:.1} coalesced) and {:.1} signals and waits behind them ({:.1} riding signals); on the title's threads \
         {:.3} ms taking the lists, {:.3} ms waiting at present ({:.1}), {:.3} at a fence ({:.1}), {:.3} at queue \
         release ({:.1}), {:.3} elsewhere ({:.1}), {:.3} for room in a full line ({:.1}); on larp-submit-ahead \
         {:.3} ms running them, begun {:.3} ms after enqueue on average and {:.3} at most, {} runs over 8 ms late; \
         at most {} calls waiting",
        per(s[CALLS]),
        per(s[LISTS]),
        per(s[COALESCED]),
        per(s[OTHER]),
        per(s[RODE_SIGNALS]),
        ms(s[TAKE_US]),
        present.1,
        present.0,
        fence.1,
        fence.0,
        release.1,
        release.0,
        other.1,
        other.0,
        ms(s[FULL_US]),
        per(s[FULL]),
        ms(s[RUN_US]),
        s[DELAY_US] as f64 / 1e3 / runs as f64,
        s[DELAY_MOST_US] as f64 / 1e3,
        s[LATE],
        s[QUEUED_MOST],
    );
}

#[cfg(test)]
mod tests {
    use super::{BatchKind, Drain, Work, opted_value, pop_batch, push, wait_all};
    use crate::queue::Ahead;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    #[test]
    fn opt_in_parsing_accepts_expected_values() {
        assert!(opted_value("1"));
        assert!(opted_value(" 1 "));
        assert!(opted_value("on"));
        assert!(opted_value("ON"));
        assert!(opted_value("true"));
        assert!(!opted_value("0"));
        assert!(!opted_value("off"));
        assert!(!opted_value("false"));
        assert!(!opted_value(""));
        assert!(!opted_value("2"));
    }

    #[test]
    fn pop_batch_coalesces_matching_independent_lists_only() {
        let now = Instant::now();
        let mut q = VecDeque::new();
        // Three matching independent submissions on queue 1 / host queue 0.
        q.push_back((Work::Lists(Ahead::test_stub(1, 0, 2, false)), now));
        q.push_back((Work::Lists(Ahead::test_stub(1, 0, 3, false)), now));
        q.push_back((Work::Lists(Ahead::test_stub(1, 0, 1, false)), now));
        // Followed by a different title queue (must not coalesce).
        q.push_back((Work::Lists(Ahead::test_stub(2, 0, 4, false)), now));
        // Followed by same title queue 2 but with a cut/wait tail (must not coalesce).
        q.push_back((Work::Lists(Ahead::test_stub(2, 0, 5, true)), now));
        // Followed by another independent submission on queue 2 (cannot coalesce onto tailed one).
        q.push_back((Work::Lists(Ahead::test_stub(2, 0, 1, false)), now));

        let b1 = pop_batch(&mut q).expect("first coalesced batch");
        assert_eq!(b1.items, 3);
        assert_eq!(b1.coalesced_lists, 2);
        assert_eq!(b1.rode_signals, 0);
        match b1.kind {
            BatchKind::Lists { ahead, signals } => {
                assert_eq!(ahead.lists(), 6);
                assert!(signals.is_empty());
            }
            _ => panic!("expected Lists batch"),
        }

        // Queue 2 independent submission stops before tailed submission.
        let b2 = pop_batch(&mut q).expect("second batch");
        assert_eq!(b2.items, 1);
        assert_eq!(b2.coalesced_lists, 0);

        // Tailed submission runs solo and does not pull the following independent submission.
        let b3 = pop_batch(&mut q).expect("tailed batch");
        assert_eq!(b3.items, 1);
        assert_eq!(b3.coalesced_lists, 0);

        let b4 = pop_batch(&mut q).expect("final batch");
        assert_eq!(b4.items, 1);
        assert_eq!(b4.coalesced_lists, 0);
        assert!(q.is_empty());
    }

    #[test]
    fn pop_batch_stops_coalescing_at_intervening_call_or_host_queue_change() {
        let now = Instant::now();
        let mut q = VecDeque::new();
        q.push_back((Work::Lists(Ahead::test_stub(1, 0, 1, false)), now));
        q.push_back((Work::Lists(Ahead::test_stub(1, 1, 2, false)), now)); // different host queue
        q.push_back((Work::Call(Box::new(|| {})), now));
        q.push_back((Work::Lists(Ahead::test_stub(1, 1, 3, false)), now));

        let b1 = pop_batch(&mut q).unwrap();
        assert_eq!(b1.items, 1);
        assert_eq!(b1.coalesced_lists, 0);

        let b2 = pop_batch(&mut q).unwrap();
        assert_eq!(b2.items, 1);
        assert_eq!(b2.coalesced_lists, 0);

        let b3 = pop_batch(&mut q).unwrap();
        assert_eq!(b3.items, 1);
        assert!(matches!(b3.kind, BatchKind::Call(_)));

        let b4 = pop_batch(&mut q).unwrap();
        assert_eq!(b4.items, 1);
        assert!(q.is_empty());
    }

    #[test]
    fn pop_batch_attaches_trailing_signals_as_riders_without_reordering() {
        let mut raw_fence: crate::object::This = std::ptr::null();
        assert_eq!(
            crate::fence::create(
                std::ptr::null(),
                0,
                0,
                &crate::fence::FENCE_IIDS[0],
                &mut raw_fence,
            ),
            crate::object::S_OK
        );
        let f1 = crate::fence::FenceRef::retain(raw_fence);
        let f2 = crate::fence::FenceRef::retain(raw_fence);
        let now = Instant::now();
        let mut q = VecDeque::new();
        q.push_back((Work::Lists(Ahead::test_stub(1, 0, 1, false)), now));
        q.push_back((Work::Lists(Ahead::test_stub(1, 0, 2, false)), now));
        q.push_back((Work::Signal { queue: 1, fence: f1, value: 10 }, now));
        q.push_back((Work::Signal { queue: 1, fence: f2, value: 20 }, now));
        // A following Lists must stay in the next batch so Signals stay strictly ordered between them.
        q.push_back((Work::Lists(Ahead::test_stub(1, 0, 1, false)), now));

        let b1 = pop_batch(&mut q).expect("lists + riding signals");
        assert_eq!(b1.items, 4);
        assert_eq!(b1.coalesced_lists, 1);
        assert_eq!(b1.rode_signals, 2);
        match b1.kind {
            BatchKind::Lists { ahead, signals } => {
                assert_eq!(ahead.lists(), 3);
                assert_eq!(signals.len(), 2);
                assert_eq!(signals[0].2, 10);
                assert_eq!(signals[1].2, 20);
            }
            _ => panic!("expected Lists batch with riding signals"),
        }

        let b2 = pop_batch(&mut q).expect("following Lists stays after signals");
        assert_eq!(b2.items, 1);
        assert_eq!(b2.coalesced_lists, 0);
        assert_eq!(b2.rode_signals, 0);
        assert!(q.is_empty());
        // Release the initial reference created by `crate::fence::create`.
        let rel: extern "system" fn(crate::object::This) -> u32 =
            unsafe { std::mem::transmute(*(*raw_fence).table().add(2)) };
        assert_eq!(rel(raw_fence), 0);
    }

    #[test]
    fn worker_coalesces_lists_and_completes_wait_all_accounting() {
        let q = Ahead::make_test_queue();
        let q_addr = q as usize;
        let ran = Arc::new(Mutex::new(Vec::new()));
        // Pause worker briefly on the first item so subsequent stub Lists queue up and coalesce.
        push(Work::Call(Box::new(|| {
            std::thread::sleep(std::time::Duration::from_millis(5));
        })));
        for _ in 0..16 {
            push(Work::Lists(Ahead::test_stub(q_addr, 0, 1, false)));
        }
        let ran_clone = Arc::clone(&ran);
        push(Work::Call(Box::new(move || {
            ran_clone.lock().unwrap().push(1u32);
        })));
        for _ in 0..8 {
            push(Work::Lists(Ahead::test_stub(q_addr, 0, 2, false)));
        }
        let ran_clone = Arc::clone(&ran);
        push(Work::Call(Box::new(move || {
            ran_clone.lock().unwrap().push(2u32);
        })));
        wait_all(Drain::Other);
        assert_eq!(*ran.lock().unwrap(), vec![1, 2]);
        let rel: extern "system" fn(crate::object::This) -> u32 =
            unsafe { std::mem::transmute(*(*q).table().add(2)) };
        assert_eq!(rel(q), 0);
    }

    /// Calls run in strict FIFO order even past a full line, and `wait_all` waits for completion.
    #[test]
    fn calls_run_in_order_and_a_drain_waits_for_them() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        for i in 0..200u32 {
            let seen = Arc::clone(&seen);
            push(Work::Call(Box::new(move || {
                if i % 50 == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                seen.lock().unwrap().push(i);
            })));
        }
        wait_all(Drain::Other);
        assert_eq!(*seen.lock().unwrap(), (0..200).collect::<Vec<_>>());
    }
}
