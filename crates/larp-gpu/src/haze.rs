//! Distance haze blur width scaling for upscaled render resolutions.
//! Adapted from Kosko4578/yotikz v4.3 (743854c3, GPL-3.0-or-later).
//!
//! `shaders/replace/68029c67dca01425.compute.hlsl` reads layer value 1
//! (`crate::descriptor::stage::layer_value`) to scale the haze diffusion mask
//! so its blur width matches a 1920px-wide reference image.
//! Override via `LARP_HAZE_BLUR=auto|title|none`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const WIDTH_VALUE: u32 = 1;
const AS_WIDE: f32 = 1920.0;

const AUTO: u32 = 0;
const TITLES: u32 = 1;
const NONE: u32 = 2;

static CHOICE: AtomicU32 = AtomicU32::new(AUTO);

fn init_from_env() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        if let Ok(v) = std::env::var("LARP_HAZE_BLUR") {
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
            AUTO => "as on a picture 1920 pixels wide",
            TITLES => "the title's own",
            _ => "none",
        };
        tracing::info!("the haze's blur of the distance: {what}");
    }
    put();
}

pub(crate) fn put() {
    init_from_env();
    let width = match CHOICE.load(Relaxed) {
        AUTO => AS_WIDE,
        TITLES => 0.0,
        _ => -1.0,
    };
    crate::descriptor::stage::layer_value(WIDTH_VALUE, width.to_bits());
}
