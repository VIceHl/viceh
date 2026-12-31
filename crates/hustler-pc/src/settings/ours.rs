//! Options that `larp-game`'s table does not have: those of the panels, which the older program keeps in its own menu code under the same keys (so one
//! `settings.ini` serves both programs), and those of this renderer. The latter were environment variables at first, and each part still reads its
//! own when the program starts: [`to_environment`] writes there what the player chose. A variable somebody set wins, as with every option.
//!
//! They have [`Target::PanelScale`] for a target, as the older program's extra ones do: they are told apart by their keys.
use larp_game::settings::{Choice, Page, Setting, Target, When};

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];

macro_rules! percentages {
    ($($n:literal),+) => { &[$(c(concat!(stringify!($n), "%"), $n as f64 / 100.0)),+] };
}

const fn live(key: &'static str, label: &'static str, about: &'static str, choices: &'static [Choice], env: &'static str) -> Setting {
    Setting { key, page: Page::Picture, label, about, target: Target::PanelScale, choices, when: When::Now, env: Some(env) }
}

const fn start(key: &'static str, label: &'static str, about: &'static str, choices: &'static [Choice], env: &'static str) -> Setting {
    Setting { when: When::Start("the renderer reads it when it starts"), ..live(key, label, about, choices, env) }
}

const LEVELS: &[Choice] = &[c("console", -1.0), c("low", 0.0), c("medium", 1.0), c("high", 2.0), c("ultra", 3.0)];

/// The options one of ours stands for. Those the engine reads by all we know; `graphics_quality_preset` and `texture_quality` of its own nobody reads.
const GROUPS: [(&str, &[&str]); 2] = [
    (
        "pc_quality",
        &[
            "directional_shadow_quality", "local_shadow_quality", "shadow_soft_shadows", "global_illumination_quality", "lighting_quality",
            "reflection_quality", "mirror_quality", "volumetrics_quality", "volumetrics_lighting_quality", "water_quality", "water_lighting_quality",
            "particle_quality", "subsurface_scatter_quality", "decal_quality", "fur_display_quality", "tree_quality",
        ],
    ),
    (
        "pc_texture_limit",
        &["texture_streaming_quality", "vehicle_max_texture_quality", "ped_max_texture_quality", "ped_prop_max_texture_quality", "weapon_max_texture_quality"],
    ),
];

/// The option of ours that `key` follows if nothing is said of it by itself.
pub(super) fn group(key: &str) -> Option<&'static str> {
    GROUPS.iter().find(|(_, members)| members.contains(&key)).map(|(group, _)| *group)
}

pub(super) fn members(group: &str) -> Option<&'static [&'static str]> {
    GROUPS.iter().find(|(key, _)| *key == group).map(|(_, members)| *members)
}

pub(super) static OURS: &[Setting] = &[
    live(
        "pc_quality",
        "Graphics preset",
        "Sets shadows, light, reflections, water and effects at once. A choice on the Advanced tab wins over it. Reflections follow at the next start.",
        LEVELS,
        "LARP_PC_QUALITY",
    ),
    live(
        "pc_texture_limit",
        "Texture limits",
        "The finest textures for people, vehicles and weapons, and how well they stream. A choice on the Advanced tab wins over it.",
        LEVELS,
        "LARP_PC_TEXTURE_LIMIT",
    ),
    live(
        "panel_position",
        "Performance overlay position",
        "Choose which corner of the screen shows the performance overlay.",
        &[c("top-left", 0.0), c("top-right", 1.0), c("bottom-left", 2.0), c("bottom-right", 3.0)],
        "LARP_PANEL_POSITION",
    ),
    live(
        "menu_scale",
        "Settings menu size",
        "Resize the settings menu and its text. The menu stays centered.",
        percentages!(75, 80, 85, 90, 95, 100, 105, 110, 115),
        "LARP_MENU_SCALE",
    ),
    live(
        "overlay_opacity",
        "Overlay opacity",
        "How solid the settings panel and the notices are. F9 has an opacity of its own, except in the Classic design. Text stays solid.",
        percentages!(40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100),
        "LARP_OVERLAY_OPACITY",
    ),
    // How the panels look. A design gives each of the others the value it has without a choice ([`usual_in`]).
    live(
        "panel_design",
        "Design",
        "How the launcher, F9, F10 and the notices look. Each design brings its own values for the options below. Classic is the one of earlier versions.",
        &[c("VIceH", 0.0), c("VIceH-Marina", 1.0), c("Classic", 2.0)],
        "LARP_PANEL_DESIGN",
    ),
    live(
        "panel_theme",
        "Panel colors",
        "The colors of F9, F10 and the notices. As in the launcher follows the launcher's theme, also while the game runs.",
        &[
            c("as in the launcher", 0.0), c("vice", 1.0), c("ember-vodka", 2.0), c("obsidian", 3.0), c("paper", 4.0), c("ocean", 5.0), c("coast", 6.0),
            c("sunrise", 7.0),
        ],
        "LARP_PANEL_THEME",
    ),
    live("panel_glass", "Glass", "The game shows through F9 and F10 blurred and dimmed, so they can be more transparent and still be read.", SWITCH, "LARP_PANEL_GLASS"),
    live("panel_blur", "Glass blur", "How much the glass blurs the game behind it.", &[c("low", 0.0), c("medium", 1.0), c("high", 2.0)], "LARP_PANEL_BLUR"),
    live("panel_bend", "Bent edges", "The glass bends the picture along its edges, as a lens does.", SWITCH, "LARP_PANEL_BEND"),
    live("panel_rim", "Light edge", "A thin line of light around the panels instead of one in the theme's colors.", SWITCH, "LARP_PANEL_RIM"),
    live("panel_round", "Round corners", "Rounder corners on panels, buttons and bars.", SWITCH, "LARP_PANEL_ROUND"),
    live("panel_slant", "Slanted shapes", "Titles, bars and labels lean to the right.", SWITCH, "LARP_PANEL_SLANT"),
    live("panel_calm", "Calm accents", "The accent color is a tint and a thin line instead of a full area.", SWITCH, "LARP_PANEL_CALM"),
    live(
        "panel_readable",
        "Keep text readable",
        "Raises a panel's opacity where its text would be hard to read over a bright or dark picture.",
        SWITCH,
        "LARP_PANEL_READABLE",
    ),
    live(
        "f9_opacity",
        "F9 opacity",
        "How solid the background of F9 is over the picture. 0% leaves only the figures. On a black bar it is always solid.",
        percentages!(0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100),
        "LARP_F9_OPACITY",
    ),
    live(
        "f9_place",
        "F9 place",
        "On a monitor wider than the picture, F9 can stand on the black bar beside it. Without a bar it lies over the picture.",
        &[c("black bars", 0.0), c("over the picture", 1.0)],
        "LARP_F9_PLACE",
    ),
    live(
        "f9_simple",
        "Simple F9",
        "What F9 shows when it is set to Simple: a small card in a corner, or one line along the edge of the screen.",
        &[c("card", 0.0), c("bar", 1.0)],
        "LARP_F9_SIMPLE",
    ),
    live(
        "f9_bar_inside",
        "Bar over the picture only",
        "The F9 bar ends where the picture does. Off lets it go across the black bars, too, with its first and last figures on them.",
        SWITCH,
        "LARP_F9_BAR_INSIDE",
    ),
    // What the full performance overlay shows. What is off is not asked for either.
    live("f9_all", "All F9 figures", "Shows every figure below, whatever its own switch says.", SWITCH, "LARP_F9_ALL"),
    live("f9_frames", "Frame times", "The graph of the last frames, the slowest ones and the longest of the last minute.", SWITCH, "LARP_F9_FRAMES"),
    live("f9_cpu_load", "CPU load", "How busy the processor is: with the game alone, and with everything on the PC.", SWITCH, "LARP_F9_CPU_LOAD"),
    live("f9_cpu_clock", "CPU clock", "The average clock of the processor's cores.", SWITCH, "LARP_F9_CPU_CLOCK"),
    live("f9_cpu_power", "CPU power", "How much power the processor takes, in watts. Windows measures it on some PCs only.", SWITCH, "LARP_F9_CPU_POWER"),
    live("f9_busiest_thread", "Busiest thread", "How much of one core the game's busiest thread takes. Near 100% it holds the frame rate back.", SWITCH, "LARP_F9_BUSIEST_THREAD"),
    live("f9_ram", "RAM in use", "The memory the game has in use now.", SWITCH, "LARP_F9_RAM"),
    live("f9_ram_reserved", "Reserved memory", "What the game has asked Windows for. Much of it is never used, so it is larger than the RAM in use.", SWITCH, "LARP_F9_RAM_RESERVED"),
    live("f9_large_pages", "Large pages", "The game's memory in pages of 2 MiB, from the viceh-lpages helper. Shown only while large memory pages are on.", SWITCH, "LARP_F9_LARGE_PAGES"),
    live("f9_gpu_load", "GPU load", "How busy the graphics card is, with everything that draws.", SWITCH, "LARP_F9_GPU_LOAD"),
    live("f9_gpu_clock", "GPU clock", "The clock the graphics card runs at now.", SWITCH, "LARP_F9_GPU_CLOCK"),
    live("f9_gpu_temperature", "GPU temperature", "The temperature the graphics card's driver tells Windows.", SWITCH, "LARP_F9_GPU_TEMPERATURE"),
    live("f9_gpu_power", "GPU power", "How much power the graphics card takes, in percent of its own limit.", SWITCH, "LARP_F9_GPU_POWER"),
    live("f9_vram", "VRAM", "The graphics card's memory: what the game uses, and what Windows lets it have.", SWITCH, "LARP_F9_VRAM"),
    live("f9_limiter", "What holds it back", "Says when the graphics card, the processor or VRAM is what limits the frame rate.", SWITCH, "LARP_F9_LIMITER"),
    live("f9_stutters", "Stutters", "How many frames of the last minute took far longer than those before them.", SWITCH, "LARP_F9_STUTTERS"),
    live("f9_picture", "Picture size and upscaler", "The size the game draws at, the size it shows, and what makes the one from the other.", SWITCH, "LARP_F9_PICTURE"),
    start(
        "pc_render_scale",
        "Render resolution",
        "The part of the output's width and height the game draws before its own upscaler. The game's own is 67%. 100% draws every pixel.",
        &[c("50%", 0.5), c("59%", 0.59), c("67%", 0.6667), c("77%", 0.77), c("100%", 1.0)],
        "LARP_PC_SCALE",
    ),
    start("pc_vsync", "V-Sync", "Every frame waits for the screen's refresh. No tearing, but more input delay.", SWITCH, "LARP_VSYNC"),
    start(
        "pc_black_bars",
        "Keep the picture's shape",
        "On a monitor of another shape, black bars keep the picture's own. F9 and F10 may lie on them. Off stretches it over the monitor.",
        SWITCH,
        "LARP_PC_PILLARBOX",
    ),
    start(
        "pc_ray_tracing",
        "Ray tracing",
        "Off leaves out everything that traces rays. Shade turns black and reflections go. Only to find out what a problem comes from.",
        SWITCH,
        "LARP_PC_RENDER_RAYS",
    ),
    start(
        "pc_recording_threads",
        "Recording threads",
        "How many threads record the frame. Auto takes half of the processor's, 6 to 8. 5 is the console's.",
        &[c("auto", 0.0), c("5", 5.0), c("6", 6.0), c("7", 7.0), c("8", 8.0)],
        "LARP_SUBRENDER_WORKERS",
    ),
    start(
        "pc_kept_pipelines",
        "Pipelines in memory",
        "How many finished pipelines stay in memory. More of them means fewer waits in new places, at up to 0.5 MB each. Auto goes by your RAM.",
        &[c("auto", 0.0), c("2048", 2048.0), c("4096", 4096.0), c("8192", 8192.0), c("16384", 16384.0)],
        "LARP_PC_RENDER_PIPELINES",
    ),
    start(
        "pc_prepare_shaders",
        "Prepare shaders before play",
        "Compiles missing shaders in a window before the game begins. Off starts at once and compiles while you play, which stutters.",
        SWITCH,
        "LARP_PC_RENDER_PREPARE",
    ),
    start(
        "pc_texture_cache",
        "Texture cache on disk",
        "Keeps unpacked textures on disk, up to this size, so they load faster the next time.",
        &[c("off", 0.0), c("10 GB", 10.0), c("20 GB", 20.0), c("40 GB", 40.0), c("80 GB", 80.0)],
        "LARP_DSTORAGE_CACHE_GB",
    ),
];

/// The options whose value without a choice is the design's.
pub(crate) const OF_A_DESIGN: [&str; 8] =
    ["panel_glass", "panel_blur", "panel_bend", "panel_rim", "panel_round", "panel_slant", "panel_calm", "overlay_opacity"];

/// What such an option is in a design, by the number `panel_design` has for it.
pub(crate) fn usual_in(design: u32, key: &str) -> Option<&'static str> {
    let switch = |on: bool| Some(if on { "on" } else { "off" });
    let (marina, classic) = (design == 1, design == 2);
    match key {
        "panel_glass" | "panel_rim" | "panel_round" | "panel_calm" => switch(marina),
        "panel_slant" => switch(!marina),
        "panel_blur" => Some("medium"),
        "panel_bend" => Some("on"),
        "overlay_opacity" => Some(if classic { "100%" } else if marina { "60%" } else { "80%" }),
        _ => None,
    }
}

/// What one of them is if nobody says anything.
pub(super) fn usual(key: &str) -> Option<&'static str> {
    Some(match key {
        "panel_design" => "VIceH",
        "panel_theme" => "as in the launcher",
        "panel_readable" | "f9_limiter" | "f9_stutters" | "f9_picture" => "on",
        "f9_opacity" => "40%",
        "f9_place" => "black bars",
        "f9_simple" => "card",
        "f9_bar_inside" => "off",
        "panel_position" => "top-right",
        "pc_quality" | "pc_texture_limit" => "console",
        "menu_scale" => "100%",
        "f9_frames" | "f9_gpu_load" | "f9_vram" | "f9_cpu_load" | "f9_ram" | "f9_ram_reserved" => "on",
        "f9_all" | "f9_gpu_clock" | "f9_gpu_temperature" | "f9_gpu_power" | "f9_cpu_clock" | "f9_cpu_power" | "f9_busiest_thread" | "f9_large_pages" => "off",
        "pc_render_scale" => "67%",
        "pc_vsync" => "off",
        "pc_black_bars" | "pc_ray_tracing" | "pc_prepare_shaders" => "on",
        "pc_recording_threads" | "pc_kept_pipelines" => "auto",
        "pc_texture_cache" => "20 GB",
        _ => return usual_in(0, key),
    })
}

/// The variable a part reads at the start, and what stands in it for `value` (nothing: the option leaves it alone). The older program's own options are here,
/// too, where this program has the same under another name.
fn said(def: &Setting, value: f64) -> Option<(&'static str, String)> {
    let switch = |name| Some((name, if value == 0.0 { "0" } else { "1" }.to_owned()));
    let number = |name| (value > 0.0).then(|| (name, format!("{value:.0}")));
    match def.key {
        // (67% is the game's own number, which nothing has to change.)
        "pc_render_scale" if (value - 0.6667).abs() < 1e-3 => None,
        "pc_render_scale" => Some(("LARP_PC_SCALE", value.to_string())),
        "pc_vsync" => switch("LARP_VSYNC"),
        "pc_black_bars" => switch("LARP_PC_PILLARBOX"),
        "pc_ray_tracing" => switch("LARP_PC_RENDER_RAYS"),
        "pc_prepare_shaders" => switch("LARP_PC_RENDER_PREPARE"),
        "pc_recording_threads" => number("LARP_SUBRENDER_WORKERS"),
        "pc_kept_pipelines" => number("LARP_PC_RENDER_PIPELINES"),
        "pc_texture_cache" => Some(("LARP_DSTORAGE_CACHE_GB", format!("{value:.0}"))),
        "anisotropic_filtering" => Some(("LARP_ANISO", if value == 0.0 { "0" } else { "16" }.into())),
        "rain_fix" => switch("LARP_RAIN_FIX"),
        "texture_sharpness" => Some(("LARP_SECONDARY_MIP_BIAS", ["sharp", "soft", "off"].get(value as usize)?.to_string())),
        _ => None,
    }
}

/// Lets the parts that read a variable when they begin find what the player chose. `all`: each option, and its value or what it usually is.
///
/// Before any of them begins. (Windows keeps the variables under a lock of its own, so other threads may read meanwhile.)
pub(super) fn to_environment<'a>(all: impl Iterator<Item = (&'a Setting, f64)>) {
    for (name, text) in all.filter_map(|(def, value)| said(def, value)) {
        if std::env::var_os(name).is_none_or(|v| v.is_empty()) {
            tracing::debug!("settings: {name}={text}");
            // SAFETY: on Windows this is safe with other threads about.
            unsafe { std::env::set_var(name, text) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_game::settings::SETTINGS;

    #[test]
    fn each_has_a_key_of_its_own_and_an_usual_value_that_is_a_choice() {
        for (i, def) in OURS.iter().enumerate() {
            assert!(!SETTINGS.iter().chain(&OURS[i + 1..]).any(|o| o.key == def.key), "{}", def.key);
            let usual = usual(def.key).unwrap_or_else(|| panic!("{} has none", def.key));
            assert!(def.choices.iter().any(|c| c.text == usual), "{}: {usual}", def.key);
            assert!(def.label.chars().count() <= 34 && def.about.chars().count() <= 200, "{}", def.key);
        }
        assert_eq!(usual("gamma"), None);
    }

    #[test]
    fn each_design_has_a_value_for_what_is_the_designs() {
        for key in OF_A_DESIGN {
            let def = OURS.iter().find(|d| d.key == key).unwrap();
            for design in 0..3 {
                let usual = usual_in(design, key).unwrap();
                assert!(def.choices.iter().any(|c| c.text == usual), "{key} in {design}: {usual}");
            }
        }
        assert_eq!([0, 1, 2].map(|d| usual_in(d, "panel_glass").unwrap()), ["off", "on", "off"]);
        assert_eq!(usual_in(2, "overlay_opacity"), Some("100%"));
    }

    /// An option that counts from the next start has a variable a part reads, or it would do nothing.
    #[test]
    fn what_counts_from_the_start_on_reaches_a_part() {
        for def in OURS {
            let any = def.choices.iter().any(|c| said(def, c.value).is_some());
            assert_eq!(any, matches!(def.when, When::Start(_)), "{}", def.key);
        }
        let of = |key: &str, value| said(OURS.iter().find(|d| d.key == key).unwrap(), value);
        assert_eq!(of("pc_render_scale", 0.6667), None);
        assert_eq!(of("pc_render_scale", 0.77), Some(("LARP_PC_SCALE", "0.77".into())));
        assert_eq!(of("pc_recording_threads", 0.0), None);
        assert_eq!(of("pc_texture_cache", 0.0), Some(("LARP_DSTORAGE_CACHE_GB", "0".into())));
        assert_eq!(of("pc_black_bars", 1.0), Some(("LARP_PC_PILLARBOX", "1".into())));
    }
}
