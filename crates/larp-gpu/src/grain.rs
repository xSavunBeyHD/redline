//! Indirect lighting probe jitter (`CS_FinalGather`) reduction.
//! Adapted from Kosko4578/yotikz v4.3 (743854c3, GPL-3.0-or-later).
//!
//! `larp-shader` `emit/by_hash/lessened.rs` reads layer value 2
//! (`crate::descriptor::stage::layer_value`) to shorten the random probe
//! offset in dark/disoccluded areas (default: 0.5 = half the title's jitter).
//! Override via `LARP_LIGHT_GRAIN=auto|title|none`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const SHARE_VALUE: u32 = 2;

const AUTO: u32 = 0;
const TITLES: u32 = 1;
const NONE: u32 = 2;

static CHOICE: AtomicU32 = AtomicU32::new(AUTO);

fn init_from_env() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        if let Ok(v) = std::env::var("LARP_LIGHT_GRAIN") {
            let c = match v.trim().to_ascii_lowercase().as_str() {
                "title" | "titles" | "0" => TITLES,
                "none" | "off" => NONE,
                _ => AUTO,
            };
            CHOICE.store(c, Relaxed);
        }
    });
}

pub fn ask(choice: u32) {
    init_from_env();
    let choice = choice.min(NONE);
    if CHOICE.swap(choice, Relaxed) != choice {
        let what = match choice {
            AUTO => "half the title's",
            TITLES => "the title's own",
            _ => "none",
        };
        tracing::info!("the indirect light's random shift: {what}");
    }
    put();
}

pub(crate) fn put() {
    init_from_env();
    let share: f32 = match CHOICE.load(Relaxed) {
        AUTO => 0.5,
        TITLES => 0.0,
        _ => 1.0,
    };
    crate::descriptor::stage::layer_value(SHARE_VALUE, share.to_bits());
}
