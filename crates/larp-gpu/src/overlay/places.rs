//! Each visible place has a latest view, at most one outstanding redraw
//! and a cached result (including "does not fit"). Only presents request
//! redraws, so input polls between two frames coalesce.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Instant;

use larp_overlay::settings::{Row, SettingsMotion, Target};
use larp_overlay::{Notice, PerfView, Point, SettingsView, Theme};
use super::copy::{self, Output, Pool, Prepared};
use super::fit::{self, Room};
use crate::host::Host;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Middle,
    Corner,
    Top,
    Alert,
}

// Notices avoid the panels recorded before them. F10 has the advisor's
// information already and must stay above the non-interactive F9 panel.
pub(super) const PLACES: [Place; 4] = [Place::Corner, Place::Top, Place::Alert, Place::Middle];

enum Scene {
    Settings(SettingsView),
    Perf(PerfView),
    Notice(Notice),
}

struct Slot {
    scene: Arc<Scene>,
    pool: Arc<Mutex<Pool>>,
    pending: Option<Arc<Job>>,
    drawn: Option<Drawn>,
    presented: Option<Arc<Job>>,
}

pub(super) struct Job {
    scene: Arc<Scene>,
    output: Output,
    room: Room,
    pool: Arc<Mutex<Pool>>,
}

struct Drawn {
    job: Arc<Job>,
    panel: Option<Arc<Prepared>>,
}

static SLOTS: [Mutex<Option<Slot>>; 4] = [const { Mutex::new(None) }; 4];
static SHOWN: AtomicU32 = AtomicU32::new(0);
static STARTUP_ARMED: AtomicBool = AtomicBool::new(true);

const MENU_ANIM_SECS: f32 = 0.165;
const MENU_SLIDE_PX: f32 = 14.0;
const TOAST_IN_SECS: f32 = 0.18;
const TOAST_HOLD_SECS: f32 = 2.50;
const TOAST_OUT_SECS: f32 = 0.35;
const TOAST_TOTAL_SECS: f32 = TOAST_IN_SECS + TOAST_HOLD_SECS + TOAST_OUT_SECS;

pub(super) fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub(super) fn step_lerp(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    let dt = dt.clamp(0.0, 0.05);
    let k = 1.0 - (-rate * dt).exp();
    current + (target - current) * k
}

pub(super) fn menu_slide_for_alpha(eased_alpha: f32, scale: f32) -> i32 {
    ((1.0 - eased_alpha.clamp(0.0, 1.0)) * MENU_SLIDE_PX * scale.max(0.5)).round() as i32
}

pub(super) fn menu_fade_slide(progress: f32, scale: f32) -> (f32, i32) {
    let eased = ease_out_cubic(progress);
    (eased, menu_slide_for_alpha(eased, scale))
}

pub(super) fn toast_fade_slide(elapsed: f32) -> Option<(f32, i32)> {
    if !elapsed.is_finite() || elapsed < 0.0 || elapsed >= TOAST_TOTAL_SECS {
        return None;
    }
    if elapsed < TOAST_IN_SECS {
        let e = ease_out_cubic(elapsed / TOAST_IN_SECS);
        Some((e, ((1.0 - e) * -8.0).round() as i32))
    } else if elapsed < TOAST_IN_SECS + TOAST_HOLD_SECS {
        Some((1.0, 0))
    } else {
        let out = (elapsed - TOAST_IN_SECS - TOAST_HOLD_SECS) / TOAST_OUT_SECS;
        let e = ease_out_cubic(out);
        Some((1.0 - e, (e * -6.0).round() as i32))
    }
}

pub(super) fn startup_toast_text(rdna2: bool, tiled_alias: bool, f16_alu: bool) -> String {
    let mut parts: Vec<&str> = vec!["REDLINE"];
    if rdna2 {
        parts.push("RDNA 2");
    }
    parts.push(if tiled_alias { "Tiled Alias ON" } else { "Placed Alias" });
    if f16_alu {
        parts.push("F16 ALU ON");
    }
    parts.push("F10 Ayarlar");
    parts.join(" · ")
}

struct MenuAnim {
    progress: f32,
    opening: bool,
    last: Option<Instant>,
    closing_panel: Option<Arc<Prepared>>,
}

static MENU_ANIM: Mutex<MenuAnim> = Mutex::new(MenuAnim {
    progress: 0.0,
    opening: false,
    last: None,
    closing_panel: None,
});

struct TabAnim {
    tab: usize,
    cur_y: Option<f32>,
    hover: Option<Target>,
    hover_alpha: f32,
    last: Option<Instant>,
    settling: bool,
}

static TAB_ANIM: Mutex<TabAnim> = Mutex::new(TabAnim {
    tab: 0,
    cur_y: None,
    hover: None,
    hover_alpha: 1.0,
    last: None,
    settling: false,
});

struct StartupToast {
    started: Instant,
    text: String,
    pool: Arc<Mutex<Pool>>,
    cached: Option<((u32, u32, u32), Arc<Prepared>)>,
}

static STARTUP_TOAST: Mutex<Option<StartupToast>> = Mutex::new(None);

fn arm_startup_toast() {
    let rdna2 = larp_shader::emit::host_is_rdna2();
    let tiled = crate::poolheap::alias_tiled_enabled();
    let f16 = larp_shader::emit::f16_alu_enabled();
    let text = startup_toast_text(rdna2, tiled, f16);
    let mut guard = STARTUP_TOAST.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(StartupToast {
        started: Instant::now(),
        text,
        pool: Arc::default(),
        cached: None,
    });
}

fn startup_toast_active() -> bool {
    let mut guard = STARTUP_TOAST.lock().unwrap_or_else(|e| e.into_inner());
    let Some(toast) = guard.as_ref() else { return false };
    if toast.started.elapsed().as_secs_f32() >= TOAST_TOTAL_SECS {
        *guard = None;
        return false;
    }
    true
}

pub(super) fn startup_toast_panel(
    host: &Host, output: Output, room: Room,
) -> Option<(Arc<Prepared>, i32, f32)> {
    let mut guard = STARTUP_TOAST.lock().unwrap_or_else(|e| e.into_inner());
    let toast = guard.as_mut()?;
    let elapsed = toast.started.elapsed().as_secs_f32();
    let Some((alpha, dy)) = toast_fade_slide(elapsed) else {
        *guard = None;
        return None;
    };
    let key = (output.size.0, output.size.1, u32::from(room.corner_left.is_some()));
    if let Some((cached_key, panel)) = &toast.cached
        && *cached_key == key
    {
        return Some((panel.clone(), dy, alpha));
    }
    let (width, height) = output.size;
    if width < 320 || height < 200 {
        return None;
    }
    let unit = height as f32 / 720.0;
    let scale = (0.64 * unit).max(11.0 / 13.5);
    let inset = (14.0 * unit).round() as u32;
    let most = (width.saturating_sub(2 * inset) as f32 / scale).min(520.0);
    let view = Notice::Toast { text: toast.text.clone() };
    let size = view.size(most);
    let w = (size.width * scale).round() as u32;
    let x = if room.corner_left.is_some() {
        inset
    } else {
        width.saturating_sub(inset + w)
    };
    let fit = fit::Fit { x, y: inset, scale, most };
    static THEME: OnceLock<Theme> = OnceLock::new();
    let theme = THEME.get_or_init(|| Theme::parse(&std::env::var("LARP_OVERLAY_THEME").unwrap_or_default()));
    let theme = &theme.for_opacity(output.opacity);
    let picture = view.draw_with_opacity(theme, fit.scale, fit.most, output.opacity);
    let panel = copy::prepare(host, &toast.pool, output, &picture, fit)?;
    toast.cached = Some((key, panel.clone()));
    Some((panel, dy, alpha))
}

pub(super) fn menu_motion(scale: f32) -> (f32, i32, Option<Arc<Prepared>>) {
    let mut anim = MENU_ANIM.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let dt = anim.last.replace(now).map_or(0.0, |prev| now.duration_since(prev).as_secs_f32()).clamp(0.0, 0.05);
    let step = dt / MENU_ANIM_SECS;
    if anim.opening {
        anim.progress = (anim.progress + step).min(1.0);
        anim.closing_panel = None;
    } else {
        anim.progress = (anim.progress - step).max(0.0);
        if anim.progress <= 0.0 {
            anim.closing_panel = None;
        }
    }
    let (alpha, dy) = menu_fade_slide(anim.progress, scale);
    (alpha, dy, anim.closing_panel.clone())
}

fn has_closing_menu() -> bool {
    let anim = MENU_ANIM.lock().unwrap_or_else(|e| e.into_inner());
    !anim.opening && anim.progress > 0.0 && anim.closing_panel.is_some()
}

impl Place {
    fn slot(self) -> MutexGuard<'static, Option<Slot>> {
        SLOTS[self as usize].lock().unwrap_or_else(|e| e.into_inner())
    }

    fn show(self, scene: Scene) {
        let mut guard = self.slot();
        let scene = Arc::new(scene);
        if let Some(slot) = guard.as_mut() {
            // Ordinary settings changes (a drag in particular) can arrive
            // faster than a redraw, and so can samples on a busy machine.
            // Let the redraw under way reach the screen unless its tab or
            // notice was replaced.
            let follows = match (&*slot.scene, &*scene) {
                (Scene::Settings(a), Scene::Settings(b)) => a.tab == b.tab,
                (Scene::Perf(_), Scene::Perf(_)) => true,
                _ => false,
            };
            if !follows {
                slot.pending = None;
            }
            slot.scene = scene;
        } else {
            *guard = Some(Slot {
                scene, pool: Arc::default(), pending: None, drawn: None, presented: None,
            });
            SHOWN.fetch_or(1 << self as u32, Ordering::Release);
            if self == Self::Middle {
                let mut anim = MENU_ANIM.lock().unwrap_or_else(|e| e.into_inner());
                anim.opening = true;
                anim.closing_panel = None;
                anim.last = Some(Instant::now());
            }
        }
    }

    fn hide(self) {
        let previous = {
            let mut slot = self.slot();
            SHOWN.fetch_and(!(1 << self as u32), Ordering::Release);
            slot.take()
        };
        if self == Self::Middle {
            let last_panel = previous.as_ref().and_then(|s| s.drawn.as_ref()).and_then(|d| d.panel.clone());
            let mut anim = MENU_ANIM.lock().unwrap_or_else(|e| e.into_inner());
            anim.opening = false;
            anim.last = Some(Instant::now());
            anim.closing_panel = if anim.progress > 0.0 { last_panel } else { None };
        }
        drop(previous);
    }

    pub(super) fn panel(self, host: &Host, output: Output, room: Room) -> Option<(Arc<Prepared>, Arc<Job>)> {
        let mut guard = self.slot();
        let slot = guard.as_mut()?;
        let room = if matches!(self, Self::Top | Self::Alert) { room } else { Room::default() };
        if let Some(job) = slot.request(output, room) {
            if matches!(self, Self::Middle | Self::Corner) && let Some(worker) = worker() {
                // A full channel already guarantees a scan of both slots.
                let _ = worker.try_send(());
            } else {
                // Small notices, or a machine where thread creation failed.
                drop(guard);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.draw(host)))
                    .unwrap_or_else(|_| {
                        tracing::warn!("overlay: drawing panicked");
                        Ok(None)
                    });
                guard = self.slot();
                // Another present may have replaced this request while we
                // were unlocked. Never draw its result into this back buffer.
                if !guard.as_mut()?.finish(job, result) {
                    return None;
                }
            }
        }
        let drawn = guard.as_ref()?.drawn.as_ref()?;
        Some((drawn.panel.clone()?, drawn.job.clone()))
    }
}

impl Slot {
    fn request(&mut self, output: Output, room: Room) -> Option<Arc<Job>> {
        let current = |job: &Job| job.output == output && job.room == room;
        // While dragging a slider, let one in-flight raster finish. Keep
        // the last visible panel until its replacement is ready, including
        // its exact pointer transform. Never reuse it across a resize or move.
        let compatible = |job: &Job| job.output.size == output.size
            && job.output.position == output.position && job.room == room;
        if self.pending.as_ref().is_some_and(|job| compatible(job)) {
            return None;
        }
        self.pending = None;
        if let Some(drawn) = &self.drawn {
            let tab_settling = matches!(&*self.scene, Scene::Settings(_))
                && TAB_ANIM.lock().unwrap_or_else(|e| e.into_inner()).settling;
            if current(&drawn.job) && Arc::ptr_eq(&self.scene, &drawn.job.scene) && !tab_settling {
                return None;
            }
            if !compatible(&drawn.job) || matches!(&*self.scene, Scene::Notice(_)) {
                self.drawn = None;
                self.presented = None;
            }
        }
        let job = Arc::new(Job { scene: self.scene.clone(), output, room, pool: self.pool.clone() });
        self.pending = Some(job.clone());
        Some(job)
    }

    fn finish(&mut self, job: Arc<Job>, result: Result<Option<Arc<Prepared>>, ()>) -> bool {
        // Never publish an upload from a previous session, resize or corner.
        if self.pending.as_ref().is_none_or(|pending| !Arc::ptr_eq(pending, &job)) {
            return false;
        }
        self.pending = None;
        self.drawn = result.ok().map(|panel| Drawn { job, panel });
        if self.drawn.as_ref().is_none_or(|d| d.panel.is_none()) {
            self.presented = None;
        }
        true
    }
}

impl Job {
    /// A frame-generation list rejected by cadence never moves hit targets.
    pub fn presented(self: Arc<Self>) {
        if let Some(slot) = Place::Middle.slot().as_mut()
            && Arc::ptr_eq(&slot.pool, &self.pool)
        {
            slot.presented = Some(self);
        }
    }

    /// A failure to fit or a caught panic is cached. Transient failures retry next present.
    fn draw(&self, host: &Host) -> Result<Option<Arc<Prepared>>, ()> {
        let size = self.output.size;
        let fit = match &*self.scene {
            Scene::Settings(_) => fit::settings(size, self.output.percent),
            Scene::Perf(view) => fit::corner(size, view.size(), self.output.percent, self.output.position),
            Scene::Notice(view) => fit::notice(size, self.room, view),
        };
        let Some(fit) = fit else { return Ok(None) };
        static THEME: OnceLock<Theme> = OnceLock::new();
        let theme = THEME.get_or_init(|| Theme::parse(&std::env::var("LARP_OVERLAY_THEME").unwrap_or_default()));
        let theme = &theme.for_opacity(self.output.opacity);
        let picture = match &*self.scene {
            Scene::Settings(view) => {
                let target_y = view.tab_rect(view.tab).map(|r| r.center().y);
                let (tab_indicator_y, hover_alpha) = {
                    let mut anim = TAB_ANIM.lock().unwrap_or_else(|e| e.into_inner());
                    let now = Instant::now();
                    let dt = anim.last.replace(now).map_or(0.016, |p| now.duration_since(p).as_secs_f32()).clamp(0.0, 0.05);
                    let cur_y = match (anim.cur_y, target_y) {
                        (Some(cur), Some(tgt)) => {
                            let next = step_lerp(cur, tgt, 22.0, dt);
                            if (tgt - next).abs() < 0.5 { tgt } else { next }
                        }
                        (_, Some(tgt)) => tgt,
                        (cur, None) => cur.unwrap_or(0.0),
                    };
                    if anim.hover != view.hover {
                        anim.hover = view.hover;
                        anim.hover_alpha = if view.hover.is_some() { 0.15 } else { 1.0 };
                    } else if view.hover.is_some() && anim.hover_alpha < 0.99 {
                        anim.hover_alpha = step_lerp(anim.hover_alpha, 1.0, 24.0, dt).min(1.0);
                    }
                    anim.tab = view.tab;
                    anim.cur_y = target_y.map(|_| cur_y);
                    anim.settling = target_y.is_some_and(|tgt| (tgt - cur_y).abs() >= 0.5)
                        || (view.hover.is_some() && anim.hover_alpha < 0.99);
                    (target_y.map(|_| cur_y), anim.hover_alpha)
                };
                let badge = larp_shader::emit::host_is_rdna2().then_some("RDNA 2");
                let motion = SettingsMotion { tab_indicator_y, hover_alpha, badge };
                view.draw_with_motion(theme, fit.scale, self.output.opacity, motion)
            }
            Scene::Perf(view) => view.draw_with_opacity(theme, fit.scale, self.output.opacity),
            Scene::Notice(view) => view.draw_with_opacity(theme, fit.scale, fit.most, self.output.opacity),
        };
        copy::prepare(host, &self.pool, self.output, &picture, fit).map(Some).ok_or(())
    }
}

fn worker() -> Option<&'static SyncSender<()>> {
    static WORKER: OnceLock<Option<SyncSender<()>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (wake, requests) = mpsc::sync_channel(1);
        match std::thread::Builder::new().name("larp-overlay".into()).spawn(move || draw_panels(requests)) {
            Ok(_) => Some(wake),
            Err(error) => {
                tracing::warn!(%error, "overlay: falling back to drawing on present");
                None
            }
        }
    }).as_ref()
}

fn draw_panels(requests: Receiver<()>) {
    while requests.recv().is_ok() {
        for place in [Place::Middle, Place::Corner] {
            let job = place.slot().as_ref().and_then(|s| s.pending.clone());
            let Some(job) = job else { continue };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                job.draw(crate::host::host().ok_or(())?)
            })).unwrap_or_else(|_| {
                tracing::warn!("overlay: drawing panicked");
                Ok(None)
            });
            if let Some(slot) = place.slot().as_mut() {
                slot.finish(job, result);
            }
        }
    }
}

pub fn show_settings(view: SettingsView) {
    Place::Middle.show(Scene::Settings(view));
}

/// A drag can retain the transform from its press even as F10 resizes.
#[derive(Clone, Copy)]
pub struct SettingsTransform {
    size: (u32, u32),
    fit: fit::Fit,
}

impl SettingsTransform {
    pub fn point(self, cursor: [f32; 2]) -> Point {
        self.fit.point(self.size, cursor)
    }
}

pub fn settings_transform() -> Option<SettingsTransform> {
    let output = Place::Middle.slot().as_ref()?.presented.as_ref()?.output;
    Some(SettingsTransform { size: output.size, fit: fit::settings(output.size, output.percent)? })
}

pub fn settings_point(cursor: [f32; 2]) -> Option<Point> {
    Some(settings_transform()?.point(cursor))
}

/// Whether the latest view has the same control at `point` as the picture on
/// screen, so a replacement cannot receive a click meant for the old one.
pub fn settings_point_is_current(point: Point) -> bool {
    let (presented, latest) = {
        let guard = Place::Middle.slot();
        let Some(slot) = guard.as_ref() else { return false };
        let Some(presented) = slot.presented.clone() else { return false };
        (presented, slot.scene.clone())
    };
    if Arc::ptr_eq(&presented.scene, &latest) {
        return true;
    }
    let (Scene::Settings(old), Scene::Settings(new)) = (&*presented.scene, &*latest) else { return false };
    same_target(old, new, point)
}

fn same_target(old: &SettingsView, new: &SettingsView, point: Point) -> bool {
    if old.tab != new.tab {
        return false;
    }
    let target = old.target(point);
    if target != new.target(point) {
        return false;
    }
    // A setting can appear or disappear without changing the number of
    // rows. Reset can also move to another selection at the same position.
    let row = match target {
        Some(Target::Reset) if old.selected == new.selected => old.selected,
        Some(Target::Reset) => return false,
        Some(Target::Row(i) | Target::Previous(i) | Target::Next(i) | Target::Switch(i)
            | Target::Slider(i, _) | Target::Press(i)) => i,
        _ => return true,
    };
    matches!((old.rows.get(row), new.rows.get(row)),
        (Some(Row::Setting(a)), Some(Row::Setting(b))) if a.label == b.label)
}

pub fn hide() {
    Place::Middle.hide();
}

pub(crate) fn show_perf(view: PerfView) {
    Place::Corner.show(Scene::Perf(view));
}

pub(crate) fn hide_corner() {
    Place::Corner.hide();
}

pub(crate) fn show_progress(notice: Notice) {
    Place::Top.show(Scene::Notice(notice));
}

pub(crate) fn hide_top() {
    Place::Top.hide();
}

pub(crate) fn show_notice(notice: Notice) {
    Place::Alert.show(Scene::Notice(notice));
}

pub(crate) fn hide_alert() {
    Place::Alert.hide();
}

/// The progress card is at the top of the picture.
pub(crate) fn top_shown() -> bool {
    SHOWN.load(Ordering::Acquire) & (1 << Place::Top as u32) != 0
}

pub(crate) fn menu_shown() -> bool {
    SHOWN.load(Ordering::Acquire) & (1 << Place::Middle as u32) != 0
}

pub(crate) fn shown() -> bool {
    if STARTUP_ARMED.load(Ordering::Acquire) && STARTUP_ARMED.swap(false, Ordering::AcqRel) {
        arm_startup_toast();
    }
    SHOWN.load(Ordering::Acquire) != 0 || has_closing_menu() || startup_toast_active()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::PanelPosition;

    #[test]
    fn points_follow_the_last_recorded_picture_and_notice_replaced_controls() {
        use larp_overlay::settings::{Control, Setting};
        let mut view = SettingsView {
            version: String::new(), tabs: vec!["Graphics".into(), "Display".into()], tab: 0,
            limiter: None, fps: None, vram: None, selected: 0, scroll: 0.0,
            rows: vec![Row::Setting(Setting {
                label: "Shadows".into(), control: Control::Switch(false), changed: false, tag: None,
            })],
            info: Default::default(), status: None, hints: vec![], hover: None,
        };
        let output = Output {
            size: (1901, 1067), percent: 85, opacity: 80, position: PanelPosition::TopLeft,
        };
        let fit = fit::settings(output.size, output.percent).unwrap();
        let cursor = |p: Point| [
            (fit.x as f32 + p.x * fit.scale) / output.size.0 as f32,
            (fit.y as f32 + p.y * fit.scale) / output.size.1 as f32,
        ];
        let at = (0..640).map(|y| Point::new(260.0, y as f32 + 0.5))
            .find(|&p| view.target(p) == Some(Target::Row(0))).unwrap();
        show_settings(view.clone());
        assert!(settings_point(cursor(at)).is_none());
        {
            let mut guard = Place::Middle.slot();
            let slot = guard.as_mut().unwrap();
            slot.presented = slot.request(output, Room::default());
        }
        let press = settings_transform().unwrap();
        let p = settings_point(cursor(at)).unwrap();
        assert_eq!(view.target(p), Some(Target::Row(0)));
        view.hover = Some(Target::Row(0));
        show_settings(view.clone());
        assert!(settings_point_is_current(p));
        let Row::Setting(row) = &mut view.rows[0] else { unreachable!() };
        row.label = "Reflections".into();
        show_settings(view);
        assert!(!settings_point_is_current(p));
        assert_eq!(settings_point(cursor(at)), Some(p), "a drag or the wheel goes on");
        let resized = {
            let mut guard = Place::Middle.slot();
            let slot = guard.as_mut().unwrap();
            slot.pending = None;
            slot.request(Output { percent: 115, ..output }, Room::default()).unwrap()
        };
        assert_eq!(settings_point(cursor(at)), Some(p));
        resized.presented();
        assert_ne!(settings_point(cursor(at)), Some(p));
        assert_eq!(press.point(cursor(at)), p, "the original track stays captured");
        hide();
        assert!(settings_point(cursor(at)).is_none());
        assert!(!settings_point_is_current(p));
    }

    #[test]
    fn unfit_views_stay_cached_until_scene_output_or_room_changes() {
        let scene = || Arc::new(Scene::Perf(PerfView::default()));
        let mut slot = Slot {
            scene: scene(), pool: Arc::default(), pending: None, drawn: None, presented: None,
        };
        let small = Output {
            size: (160, 90), percent: 100, opacity: 80, position: PanelPosition::TopLeft,
        };
        let room = Room::default();
        let first = slot.request(small, room).unwrap();
        assert!(slot.request(small, room).is_none());
        slot.finish(first, Ok(None));
        assert!(slot.request(small, room).is_none());
        slot.scene = scene();
        let stale = slot.request(small, room).unwrap();
        let large = Output { size: (1920, 1080), ..small };
        let next = slot.request(large, room).unwrap();
        assert!(!slot.finish(stale, Ok(None)));
        assert!(slot.drawn.is_none());
        assert!(slot.request(large, room).is_none());
        slot.finish(next, Ok(None));
        let changed = Room { top_bottom: 200, ..room };
        let retry = slot.request(large, changed).unwrap();
        slot.finish(retry, Err(()));
        assert!(slot.request(large, changed).is_some());
    }

    #[test]
    fn redraws_coalesce_live_edits_without_starving_the_worker() {
        let mut slot = Slot {
            scene: Arc::new(Scene::Perf(PerfView::default())), pool: Arc::default(),
            pending: None, drawn: None, presented: None,
        };
        let room = Room::default();
        let base = Output { size: (1920, 1080), percent: 100, opacity: 80, position: PanelPosition::TopLeft };
        for output in [base, Output { percent: 75, ..base }, Output { opacity: 40, ..base },
            Output { position: PanelPosition::TopRight, ..base }]
        {
            let job = slot.request(output, room).unwrap();
            assert!(slot.request(Output { percent: 115, ..output }, room).is_none());
            assert!(slot.finish(job, Ok(None)));
            assert!(slot.request(output, room).is_none());
        }
    }

    #[test]
    fn redline_animation_curves_and_startup_toast_flags() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.8);
        let y = step_lerp(0.0, 100.0, 22.0, 1.0); // dt clamped to 0.05 s
        assert!(y > 50.0 && y < 100.0);
        let (a0, dy0) = menu_fade_slide(0.0, 1.0);
        let (a1, dy1) = menu_fade_slide(1.0, 1.0);
        assert_eq!((a0, dy0), (0.0, MENU_SLIDE_PX as i32));
        assert_eq!((a1, dy1), (1.0, 0));
        assert!(toast_fade_slide(0.0).unwrap().0 < 0.01);
        assert_eq!(toast_fade_slide(1.0).unwrap(), (1.0, 0));
        assert!(toast_fade_slide(2.85).unwrap().0 < 1.0);
        assert!(toast_fade_slide(TOAST_TOTAL_SECS + 0.1).is_none());
        assert_eq!(
            startup_toast_text(true, true, false),
            "REDLINE · RDNA 2 · Tiled Alias ON · F10 Ayarlar"
        );
        assert_eq!(
            startup_toast_text(true, true, true),
            "REDLINE · RDNA 2 · Tiled Alias ON · F16 ALU ON · F10 Ayarlar"
        );
        assert_eq!(
            startup_toast_text(false, false, false),
            "REDLINE · Placed Alias · F10 Ayarlar"
        );
    }
}
