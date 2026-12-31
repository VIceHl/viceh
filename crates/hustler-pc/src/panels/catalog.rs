//! What stands on the menu (F10), and where: the older program's tabs and groups, in its order and with its words, and this renderer's own options among them.
//!
//! The rows are the older program's by more than their looks. `build.rs` takes the table with its groups, names, explanations, and the order and words of its
//! values out of `larp-hle/src/settings/menu/catalog.rs`, so what a new release of the shared part changes there changes here. An option of its table that does nothing
//! in this program has no row (`settings::shown`).
use std::borrow::Cow;

use larp_game::settings::{Choice, Page, Setting};
use larp_overlay::icon::Icon;

use super::{controls, figures};
use crate::settings::definitions;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Item {
    /// An option of `settings.ini`, by its key.
    Option(&'static str),
    /// Something of `bindings.ini` ([`controls`]), by its key.
    Control(&'static str),
    /// An action of the game's that a pad's button does: its place in [`ACTIONS`], or [`RESET_BUTTONS`].
    Pad(u8),
}

/// A group as the older program's table has it.
#[allow(dead_code)]
pub(super) struct Group {
    title: &'static str,
    note: Option<&'static str>,
    major: bool,
    items: &'static [Item],
}

const fn group(title: &'static str, items: &'static [Item]) -> Group {
    Group { title, items, note: None, major: false }
}

/// "light bar color" as "Light bar color".
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

#[allow(dead_code, clippy::all)]
mod shared {
    use super::*;
    include!(concat!(env!("OUT_DIR"), "/shared_menu.rs"));
    include!(concat!(env!("OUT_DIR"), "/shared_buttons.rs"));
    include!(concat!(env!("OUT_DIR"), "/shared_actions.rs"));

    /// Which buttons an action goes by.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::panels) enum Set {
        Foot,
        Drive,
        Boat,
        Fly,
        Drone,
    }

    pub(super) const RESET_BUTTONS: u8 = super::RESET_BUTTONS;
    pub(super) const PAD_GROUPS: &[Group] = BUTTONS;

    pub(super) const PARTS: [&Group; 5] = [&IMAGE, &SMOOTHNESS, &DETAIL, &EFFECTS, &EXPERIMENTAL];
    pub(super) const SHOWN: [&Group; 4] = [&SCREEN, &BRIGHTNESS, &CAMERA, &OVERLAYS];
    pub(super) const PADS: &Group = &CONTROLLER;
    pub(super) const ENGINE: [&Group; 7] = [&RENDERING, &SHADOWS, &LIGHTING, &WATER, &TEXTURES, &WORLD, &EXPERIMENTAL];
}
pub(super) use shared::{Kind, PAD_ACTIONS as ACTIONS, PadAction, Set, kind, order};

/// Whether an option is one the older program has no words for.
fn of_ours(key: &str) -> bool {
    let panels = ["panel_design", "panel_theme", "panel_blur", "panel_glass"];
    key.starts_with("pc_") || key.starts_with("f9_") || panels.contains(&key)
}

/// A value in the menu's words. (The older program's table does not have those of our options, and theirs are plain words.)
pub(super) fn choice(key: &str, text: &'static str) -> Cow<'static, str> {
    if of_ours(key) && text.starts_with(|c: char| c.is_ascii_lowercase()) { capital(text).into() } else { shared::choice(key, text) }
}

pub(super) fn relevant(key: &str, value: &dyn Fn(&str) -> f64) -> bool {
    match key {
        // (Here the game's own upscaler can be sharpened, too, and what it draws at is an option of ours.)
        "upscaler_sharpening" => true,
        "pc_render_scale" => value("upscaler") == 0.0,
        "panel_blur" | "panel_bend" => value("panel_design") != 2.0 && value("panel_glass") != 0.0,
        "panel_glass" | "panel_rim" | "panel_round" | "panel_slant" | "panel_calm" | "panel_readable" => value("panel_design") != 2.0,
        "f9_opacity" | "f9_place" | "f9_simple" | "f9_limiter" | "f9_stutters" | "f9_picture" => value("panel_design") != 2.0,
        "f9_bar_inside" => value("panel_design") != 2.0 && value("f9_simple") == 1.0,
        _ => shared::relevant(key, value),
    }
}

/// The row that puts every action back on its own button.
pub(super) const RESET_BUTTONS: u8 = u8::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    /// What is changed most, of the other pages.
    Quick,
    Graphics,
    Display,
    Panels,
    Controls,
    KeyBindings,
    Controller,
    Advanced,
}

impl Tab {
    pub(super) const ALL: [Tab; 8] = [Tab::Quick, Tab::Graphics, Tab::Display, Tab::Panels, Tab::Controls, Tab::KeyBindings, Tab::Controller, Tab::Advanced];
    /// Those of the classic design, whose options are the same ones.
    pub(super) const CLASSIC: [Tab; 6] = [Tab::Graphics, Tab::Display, Tab::Controls, Tab::KeyBindings, Tab::Controller, Tab::Advanced];

    pub(super) fn icon(self) -> Icon {
        match self {
            Tab::Quick => Icon::Quick,
            Tab::Graphics => Icon::Graphics,
            Tab::Display => Icon::Display,
            Tab::Panels => Icon::Panels,
            Tab::Controls => Icon::Mouse,
            Tab::KeyBindings => Icon::Keyboard,
            Tab::Controller => Icon::Pad,
            Tab::Advanced => Icon::Sliders,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Tab::Quick => "Quick",
            Tab::Graphics => "Graphics",
            Tab::Display => "Display",
            Tab::Panels => "Panels",
            Tab::Controls => "Controls",
            Tab::KeyBindings => "Key bindings",
            Tab::Controller => "Controller",
            Tab::Advanced => "Advanced",
        }
    }
}

/// A group as it is shown.
pub(super) struct Sheet {
    pub(super) title: &'static str,
    pub(super) note: Option<&'static str>,
    /// It begins a part of the page.
    pub(super) major: bool,
    pub(super) items: Vec<Item>,
}

fn sheet(title: &'static str, items: Vec<Item>) -> Sheet {
    Sheet { title, note: None, major: false, items }
}

/// The older program's group, with options of ours behind its own.
fn with(of: &Group, ours: &[&'static str]) -> Sheet {
    sheet(of.title, of.items.iter().copied().chain(ours.iter().map(|&key| Item::Option(key))).collect())
}

/// The older program's note over the engine's own options.
const OVERRIDES: &str = "Console settings that were never tested on PC. Some do nothing, and some can break the picture.";

/// What of the panels' look and place has a row.
const LOOK: [&str; 10] = [
    "panel_design", "panel_theme", "panel_glass", "panel_blur", "panel_bend", "panel_rim", "panel_round", "panel_slant", "panel_calm", "panel_readable",
];
const FIGURES: [&str; 4] = ["f9_opacity", "f9_place", "f9_simple", "f9_bar_inside"];

fn figures() -> Sheet {
    // (Large pages have a row only for who uses them.)
    let there = |key: &str| key != "f9_large_pages" || crate::system::viceh_pages::asked();
    let all = figures::Which::ALL.iter().chain(&figures::Which::OF_A_LOOK).filter(|(key, _)| there(key));
    sheet("F9 figures", all.map(|&(key, _)| Item::Option(key)).collect())
}

fn ours(title: &'static str, keys: &[&'static str]) -> Sheet {
    sheet(title, keys.iter().map(|&key| Item::Option(key)).collect())
}

pub(super) fn sheets(tab: Tab, classic: bool) -> Vec<Sheet> {
    let plain = |of: &&Group| with(of, &[]);
    match tab {
        Tab::Quick => vec![
            ours("Picture", &["upscaler", "upscaler_mode", "pc_render_scale", "pc_quality", "texture_detail", "frame_generation"]),
            ours("Play", &["frame_rate", "display_mode", "first_person", "motion_blur"]),
            ours("Panels", &["perf_overlay", "panel_design", "panel_theme"]),
        ],
        Tab::Panels => vec![ours("Look", &LOOK), with(shared::SHOWN[3], &FIGURES), figures()],
        Tab::Graphics => {
            let mut all: Vec<_> = shared::PARTS.iter().map(plain).collect();
            all[0] = with(shared::PARTS[0], &["pc_render_scale", "pc_quality"]);
            all[2] = with(shared::PARTS[2], &["pc_texture_limit"]);
            all
        }
        Tab::Display => {
            let mut all: Vec<_> = shared::SHOWN.iter().map(plain).collect();
            all[0] = with(shared::SHOWN[0], &["pc_vsync", "pc_black_bars"]);
            if classic {
                all.push(figures());
                all.push(ours("Panels", &LOOK));
            } else {
                all.truncate(3);
            }
            all
        }
        Tab::Controls => {
            let mut all: Vec<_> = controls::GROUPS.iter().map(|(title, keys)| sheet(title, keys.iter().map(|&k| Item::Control(k)).collect())).collect();
            all.push(plain(&shared::PADS));
            all
        }
        Tab::KeyBindings => {
            let bound = |keys: &[&'static str]| keys.iter().copied().filter(|k| controls::is_key(k)).map(Item::Control).collect();
            let mut all: Vec<_> = controls::KEYS.iter().map(|(title, keys)| sheet(title, bound(keys))).collect();
            all.push(sheet("Defaults", vec![Item::Control(controls::RESET)]));
            all
        }
        Tab::Controller => {
            // (What the input does not have here is left out: the buttons at the back of one pad, and drones, which count as aircraft.)
            let there = |item: &Item| match *item {
                Item::Pad(at) => ACTIONS.get(usize::from(at)).is_none_or(|a| a.set != Some(Set::Drone)),
                _ => false,
            };
            let some = |g: &Group| Sheet { note: if g.title == "Boats and swimming" { g.note } else { None }, ..sheet(g.title, g.items.iter().copied().filter(there).collect()) };
            shared::PAD_GROUPS.iter().map(some).filter(|s| !s.items.is_empty()).collect()
        }
        Tab::Advanced => {
            let ours = ["pc_ray_tracing", "pc_prepare_shaders", "pc_kept_pipelines", "pc_recording_threads", "pc_texture_cache"];
            let ours = sheet("PC renderer", ours.map(Item::Option).to_vec());
            let mut engine = shared::ENGINE.iter().take(6).map(plain);
            let first = engine.next();
            let overrides = Sheet { note: Some(OVERRIDES), major: true, ..sheet("Engine overrides", Vec::new()) };
            std::iter::once(ours).chain(first).chain([overrides]).chain(engine).collect()
        }
    }
}

/// An action's name and what is said of it.
pub(super) fn pad_words(at: u8) -> (&'static str, &'static str) {
    match ACTIONS.get(usize::from(at)) {
        Some(a) => (a.words.label, a.words.about),
        None => ("Reset controller buttons", "Puts every action back on its own button, on foot and in every vehicle."),
    }
}

/// An option's name and what is said of it.
pub(super) fn words(key: &str) -> (&'static str, &'static str) {
    // (The older program's speak of what is not in this program.)
    match key {
        "upscaler" => return ("Upscaling", "Rebuilds a sharp image from fewer pixels. TAAU is the game's own upscaler. FSR runs version 4 where the card has it."),
        "frame_generation" => return ("Frame generation", "Adds a frame between two of the game's for smoother motion. Needs FSR or XeSS upscaling. It adds input delay, so turn it on when the game already runs at 40 FPS or more."),
        "frame_generator" => return ("Frame generation type", "FSR and XeSS each work with either upscaler and give 2x."),
        _ => {}
    }
    let words = shared::words(key);
    (words.label, words.about)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn whatever_can_be_changed_has_one_row_with_words() {
        for (tabs, classic) in [(&Tab::ALL[1..], false), (&Tab::CLASSIC[..], true)] {
            has_one_row(tabs, classic);
        }
        // What is on the first page is on one of the others, too.
        let there: HashSet<_> = Tab::ALL[1..].iter().flat_map(|&tab| sheets(tab, false)).flat_map(|s| s.items).map(|i| format!("{i:?}")).collect();
        let first: Vec<_> = sheets(Tab::Quick, false).into_iter().flat_map(|s| s.items).collect();
        assert!(first.len() > 8 && first.iter().all(|i| there.contains(&format!("{i:?}"))));
    }

    fn has_one_row(tabs: &[Tab], classic: bool) {
        let mut rows = HashSet::new();
        for &tab in tabs {
            for sheet in sheets(tab, classic) {
                for item in sheet.items {
                    let (label, about) = match item {
                        Item::Option(key) => words(key),
                        Item::Control(key) => controls::words(key),
                        Item::Pad(at) => pad_words(at),
                    };
                    assert!((1..=34).contains(&label.chars().count()) && (1..=240).contains(&about.chars().count()), "{item:?}: {label}, {about}");
                    let key = match item {
                        Item::Option(key) => ("option", key),
                        Item::Control(key) => ("control", key),
                        // (Look behind, say, is there once for each seat.)
                        Item::Pad(_) => continue,
                    };
                    assert!(rows.insert(key), "{item:?} is there twice");
                }
            }
        }
        let missing: Vec<_> = crate::settings::shown_keys().into_iter().filter(|&key| key != "f9_large_pages" && !(classic && FIGURES.contains(&key)) && !rows.contains(&("option", key))).collect();
        assert!(missing.is_empty(), "they do something, and nobody can get at them: {missing:?}");
        let missing: Vec<_> = hustler_input::mnk::CONTROLS.iter().map(|c| c.key).filter(|key| !rows.contains(&("control", key))).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn the_words_are_the_shared_ones() {
        assert_eq!(words("draw_scale").0, "Draw distance");
        assert_eq!((words("pc_vsync").0, choice("texture_detail", "1 level down")), ("V-Sync", Cow::Borrowed("Half")));
        assert_eq!(sheets(Tab::Graphics, true).iter().map(|s| s.title).collect::<Vec<_>>(), ["Image quality", "Smoothness and response", "Detail", "Effects", "Experimental"]);
    }
}
