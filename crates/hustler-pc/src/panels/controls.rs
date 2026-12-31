//! Keys and mouse on the menu: what `bindings.ini` says, in the older program's groups and words, and what a change does to it (the input's own functions write
//! the file and go by it from the next frame on).
use hustler_input::AutoCenterMode;
use hustler_input::mnk::{self, PromptMode, SprintMode};
use larp_overlay::settings::Control;

use super::catalog::Item;

/// The older program's groups of the Controls tab, with what this program has of them.
pub(super) const GROUPS: &[(&str, &[&str])] = &[
    ("Mouse", &["AimSensitivity", "StickSensitivity", "InvertY", "WheelWeaponSwitch"]),
    ("Keyboard", &["SprintMode", "NativeActions", "AutoPadLayout", "Prompts"]),
    ("Driving", &["KeyboardDriving", "GasRamp", "VehicleAutoCenter"]),
];

/// ... and of the Key bindings tab. (A key this program does not know has no row.)
pub(super) const KEYS: &[(&str, &[&str])] = &[
    ("On foot", &["MoveUp", "MoveDown", "MoveLeft", "MoveRight", "A", "X", "LS", "RS", "Dive", "Sprint"]),
    ("Combat", &["RT", "LT", "B", "LB", "RB", "QuickThrow", "SwitchShoulder", "Focus"]),
    ("Vehicles", &["Y", "Handbrake", "Horn", "Headlights", "VehicleAim"]),
    (
        "Aircraft",
        &[
            "AircraftYawLeft", "AircraftYawRight", "AircraftPitchForward", "AircraftPitchBack", "AircraftGear",
        ],
    ),
    ("Phone and menus", &["DpadRight", "DpadUp", "View", "Menu", "DpadDown", "DpadLeft"]),
    ("Minigames", &["RightStickMouse", "LookUp", "LookDown", "LookLeft", "LookRight"]),
];

/// Every key and all of the rest as in the beginning.
pub(super) const RESET: &str = "ResetDefaults";

/// Radians for one step of the mouse, and how fast the mouse moves the stick it stands for.
const AIM: &[f32] = &[0.0004, 0.0006, 0.0008, 0.0010, 0.0012, 0.0015, 0.0018, 0.0022, 0.0026, 0.0030, 0.0040, 0.0050, 0.0060];
const STICK: &[f32] = &[0.045, 0.075, 0.100, 0.135, 0.175, 0.220, 0.280, 0.350];
const RAMPS: [u16; 6] = [0, 300, 500, 700, 1000, 1500];
const CENTRE: [AutoCenterMode; 3] = [AutoCenterMode::Off, AutoCenterMode::Auto, AutoCenterMode::On];

type Kept = Result<std::path::PathBuf, String>;

enum Field {
    Slider { steps: &'static [f32], decimals: usize, usual: f32, get: fn() -> f32, set: fn(f32) -> Kept },
    Switch { usual: bool, get: fn() -> bool, set: fn(bool) -> Kept },
    Stepper { names: &'static [&'static str], usual: usize, get: fn() -> usize, set: fn(usize) -> Kept },
}

fn place<T: PartialEq>(of: &[T], what: T) -> usize {
    of.iter().position(|t| *t == what).unwrap_or(0)
}

fn field(key: &str) -> Option<(&'static str, &'static str, Field)> {
    use Field::*;
    Some(match key {
        "AimSensitivity" => (
            "Aim sensitivity",
            "The [ and ] keys also change this while you play.",
            Slider { steps: AIM, decimals: 4, usual: 0.0015, get: mnk::aim_sensitivity, set: mnk::set_aim_sensitivity },
        ),
        "StickSensitivity" => (
            "Weapon wheel sensitivity",
            "Mouse speed in the weapon wheel and while the mouse moves the right stick.",
            Slider { steps: STICK, decimals: 3, usual: 0.135, get: mnk::stick_sensitivity, set: mnk::set_stick_sensitivity },
        ),
        "InvertY" => ("Invert Y axis", "Moving the mouse up looks down.", Switch { usual: false, get: mnk::invert_y, set: mnk::set_invert_y }),
        "WheelWeaponSwitch" => (
            "Scroll wheel switches weapons",
            "Also changes items inside the weapon wheel. Requires Extra PC keys.",
            Switch { usual: true, get: mnk::wheel_weapon_switch_enabled, set: mnk::set_wheel_weapon_switch_enabled },
        ),
        "SprintMode" => (
            "Sprint input",
            "How the optional Auto-sprint key works while you move. Match your controller layout in the game.",
            Stepper {
                names: &["Tap", "Hold A", "Click", "Hold"],
                usual: SprintMode::default() as usize,
                get: || place(&SprintMode::ALL, mnk::sprint_mode()),
                set: |i| mnk::set_sprint_mode(SprintMode::ALL[i]),
            },
        ),
        "NativeActions" => (
            "Extra PC keys",
            "Separate keys for actions that share one controller button, such as headlights, diving and quick throw.",
            Switch { usual: true, get: mnk::native_actions_enabled, set: mnk::set_native_actions_enabled },
        ),
        "AutoPadLayout" => (
            "Match controller layout",
            "Keeps on-foot controls in step with the controller layout chosen in the game.",
            Switch { usual: true, get: mnk::auto_pad_layout_enabled, set: mnk::set_auto_pad_layout },
        ),
        "Prompts" => (
            "Button icons",
            "Which button icons the game shows.",
            Stepper {
                names: &["Auto", "Keys", "Xbox", "PlayStation"],
                usual: PromptMode::default() as usize,
                get: || place(&PromptMode::ALL, mnk::prompt_mode()),
                set: |i| mnk::set_prompt_mode(PromptMode::ALL[i]),
            },
        ),
        "KeyboardDriving" => (
            "Keyboard vehicle controls",
            "PC-style controls for driving and flying. Press F5 to temporarily use on-foot controls.",
            Switch { usual: true, get: mnk::keyboard_driving_setting, set: mnk::set_keyboard_driving },
        ),
        "GasRamp" => (
            "Gas ramp",
            "How long W takes to reach full gas while driving, like an analog trigger. A quick tap stays light. Off gives full gas at once.",
            Stepper {
                names: &["Off", "0.3 s", "0.5 s", "0.7 s", "1 s", "1.5 s"],
                usual: 0,
                get: || {
                    let ms = mnk::gas_rise_ms();
                    // (Whatever the file says that is not nought is a ramp.)
                    if ms == 0 { 0 } else { (1..RAMPS.len()).min_by_key(|&i| RAMPS[i].abs_diff(ms)).unwrap_or(0) }
                },
                set: |i| mnk::set_gas_rise_ms(RAMPS[i]),
            },
        ),
        "VehicleAutoCenter" => (
            "Camera auto-center",
            "When the vehicle camera moves back behind you. Auto waits 1.5 seconds after you move the mouse. F8 switches modes while you play.",
            Stepper {
                names: &["Off", "Auto", "Original"],
                usual: AutoCenterMode::default() as usize,
                get: || place(&CENTRE, mnk::vehicle_auto_center_mode()),
                set: |i| mnk::set_vehicle_auto_center_mode(CENTRE[i]),
            },
        ),
        _ => return None,
    })
}

// The older program's words for each key (`build.rs` takes them out of `larp-hle/src/settings/menu/controls.rs`).
include!(concat!(env!("OUT_DIR"), "/shared_keys.rs"));

fn meta(key: &str) -> Option<&'static mnk::ControlMeta> {
    mnk::CONTROLS.iter().find(|c| c.key == key)
}

/// Whether it is a control that has keys.
pub(super) fn is_key(key: &str) -> bool {
    meta(key).is_some()
}

pub(super) fn words(key: &str) -> (&'static str, &'static str) {
    if let Some((label, about, _)) = field(key) {
        return (label, about);
    }
    match meta(key) {
        Some(meta) => binding_words(meta),
        None => ("Reset mouse and keyboard", "Restores every mouse and keyboard setting and every key binding."),
    }
}

/// The one of the steps that is nearest to what is set.
fn nearest(steps: &[f32], now: f32) -> usize {
    let far = |i: &usize| (steps[*i] - now).abs();
    (0..steps.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
}

/// How many values there are to go through, and which one it has. A key has none.
pub(super) fn steps(key: &str) -> (usize, usize) {
    match field(key).map(|f| f.2) {
        Some(Field::Slider { steps, get, .. }) => (steps.len(), nearest(steps, get())),
        Some(Field::Switch { get, .. }) => (2, usize::from(get())),
        Some(Field::Stepper { names, get, .. }) => (names.len(), get().min(names.len() - 1)),
        None => (0, 0),
    }
}

/// As it is shown. `shown`: a value that nobody knows of yet; `listening`: the next key is for it.
pub(super) fn control(key: &str, shown: Option<usize>, listening: bool) -> Control {
    match field(key).map(|f| f.2) {
        Some(Field::Slider { steps, decimals, get, .. }) => {
            // (A key or the file may have put it between two steps.)
            let value = shown.map_or_else(get, |i| steps[i]);
            let i = nearest(steps, value);
            let text = if value == steps[i] { format!("{value:.decimals$}") } else { format!("{value:.5}") };
            Control::Slider { value: text, fraction: i as f32 / (steps.len() - 1) as f32 }
        }
        Some(Field::Switch { get, .. }) => Control::Switch(shown.map_or_else(get, |i| i == 1)),
        Some(Field::Stepper { names, get, .. }) => {
            let index = shown.unwrap_or_else(get).min(names.len() - 1);
            Control::Stepper { value: names[index].into(), index, count: names.len() }
        }
        None if is_key(key) => Control::Key { text: if listening { "Press a key".into() } else { mnk::format_binding(key) }, listening },
        None => Control::Button("Reset".into()),
    }
}

pub(super) fn usual(key: &str) -> String {
    match field(key).map(|f| f.2) {
        Some(Field::Slider { decimals, usual, .. }) => format!("{usual:.decimals$}"),
        Some(Field::Switch { usual, .. }) => if usual { "On" } else { "Off" }.into(),
        Some(Field::Stepper { names, usual, .. }) => names[usual].into(),
        None => meta(key).map_or_else(String::new, |m| usual_key(m).into()),
    }
}

fn usual_key(meta: &mnk::ControlMeta) -> &'static str {
    if meta.default_text == "none" { "(unbound)" } else { meta.default_text }
}

pub(super) fn is_usual(key: &str) -> bool {
    // (Without a file nothing was ever chosen.)
    if !mnk::enabled() {
        return true;
    }
    match field(key).map(|f| f.2) {
        Some(Field::Slider { usual, get, .. }) => get() == usual,
        Some(Field::Switch { usual, get, .. }) => get() == usual,
        Some(Field::Stepper { usual, get, .. }) => get() == usual,
        None => meta(key).is_none_or(|m| mnk::format_binding(key) == usual_key(m)),
    }
}

/// It gets value `to`; none: what it usually is.
pub(super) fn set(key: &str, to: Option<usize>) -> Result<(), String> {
    if !mnk::enabled() {
        return Err("Mouse and keyboard are off, so nothing is kept.".into());
    }
    let done = match field(key).map(|f| f.2) {
        Some(Field::Slider { steps, usual, set, .. }) => set(to.and_then(|i| steps.get(i).copied()).unwrap_or(usual)),
        Some(Field::Switch { usual, set, .. }) => set(to.map_or(usual, |i| i == 1)),
        Some(Field::Stepper { names, usual, set, .. }) => set(to.filter(|&i| i < names.len()).unwrap_or(usual)),
        None if key == RESET => mnk::reset_defaults(),
        None => return Err(format!("there is no `{key}`")),
    };
    done.map(|_| ())
}

/// A control gets this key; none: it has none any more.
pub(super) fn bind(key: &str, to: Option<u8>) -> Result<(), String> {
    mnk::set_binding(key, to).map(|_| ())
}

/// ... or its usual ones.
pub(super) fn unbind(key: &str) -> Result<(), String> {
    mnk::restore_binding(key).map(|_| ())
}

/// It counts from the next start on.
pub(super) fn waits(item: Item) -> bool {
    item == Item::Control("Prompts")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_of_the_steps_is_what_is_set() {
        assert_eq!([0.0, 0.0022, 0.0023, 1.0].map(|v| nearest(AIM, v)), [0, 7, 7, 12]);
        assert!(AIM.is_sorted() && STICK.is_sorted());
    }

    #[test]
    fn what_it_usually_is_can_be_chosen() {
        for &key in GROUPS.iter().flat_map(|(_, keys)| *keys) {
            let (label, _, field) = field(key).unwrap_or_else(|| panic!("nobody knows {key}"));
            match field {
                Field::Slider { steps, usual, .. } => assert!(steps.contains(&usual), "{label}"),
                Field::Stepper { names, usual, .. } => assert!(usual < names.len(), "{label}"),
                Field::Switch { .. } => {}
            }
        }
        assert_eq!(words("RT").0, "Fire");
        assert!(is_key("LT") && !is_key("InvertY") && !is_key(RESET));
    }
}
