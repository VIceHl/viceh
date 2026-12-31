//! What of the shared table of options this program reads. The launcher takes this very file in, so that it shows no other options than those.
use larp_game::settings::{Setting, Target, size_of, title_lists};

/// What a pad's buttons press ([`hustler_input::remap`]): the menu has them on a page of their own.
pub(crate) const BUTTONS: &str = "controller_remap_";

/// Whether this program has it, of what an option can be. (DLSS is not connected here, and AMD's and Intel's libraries put one picture between two of
/// the game's on the cards this was seen on.)
pub(crate) fn offers(key: &str, value: f64) -> bool {
    match key {
        "upscaler" | "frame_generator" => value != 1.0,
        "frame_generation" => value <= 1.0,
        // (The engine makes no other pictures than those it lists.)
        "resolution" => title_lists(size_of(value).0, size_of(value).1),
        _ => true,
    }
}

/// This program has nothing for it to change (yet). What it has is named, so that an option the older program adds does not show before it does something.
pub(crate) fn idle(of: &Setting) -> bool {
    use Target::*;
    match of.target {
        // (The engine makes all its pictures anew for `scaling_mode`, in the sizes they had: its own upscaler has the say, see `crate::scale`.
        // Three are about a screen in the high range. Nobody found a place in the game that reads one of the last four.)
        Field { .. } => {
            let nothing = ["sync_interval", "scaling_mode", "hdr_peak_brightness", "hdr_black_level", "hdr_brightness"];
            let unread = ["desired_fps", "graphics_quality_preset", "texture_quality", "sharpen_intensity"];
            nothing.contains(&of.key) || unread.contains(&of.key)
        }
        Upscaler | UpscalerScale | Sharpening | FrameGeneration | FrameGenerator | TextureSharpness => false,
        OutputSize { .. } | DrawScale | DisplayMode | FramePacing | TextureDetail | AnisotropicFiltering | FullReflections | FirstPerson | FirstPersonFov | ScreenEffect(_) => false,
        CrowdDensity | TrafficDensity | ColorFilter | RainFix | PanelScale | PanelKey(_) | PerfOverlay | StickSensitivity(_) | StickCurve(_) => false,
        Controller(_) => !of.key.starts_with(BUTTONS),
        _ => true,
    }
}

/// What this program gives the engine where nobody chose, instead of the engine's own value: the console's 30 frames a second are not what a PC is for.
pub(crate) fn given(key: &str) -> Option<f64> {
    (key == "frame_rate").then_some(60.0)
}

/// What one of the shared options is if nobody chose, as one of its choices is called; none: only the engine knows. `small`: with the settings of the
/// smaller console. The program goes by it, its menu shows it, and the launcher shows it as "Auto".
pub(crate) fn usual(of: &Setting, small: bool) -> Option<&'static str> {
    match of.key {
        "frame_rate" => Some("60"),
        // (What is there without a choice is the game's own picture.)
        "upscaler" => Some("off"),
        "upscaler_mode" => Some(if small { "quality" } else { "performance" }),
        "frame_generator" => Some("fsr"),
        _ => of.target.layer_default(),
    }
}
