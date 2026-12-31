//! Every panel in every [`Look`], as raw premultiplied RGBA: `looks <theme> <scale> <percent> <folder>`. The first line of a file is its size.

use larp_overlay::perf::{Cpu, Full, Lows, Pipelines, Shape, Strip};
use larp_overlay::icon::Icon;
use larp_overlay::settings::{Control, Info, Rail, Row, Setting, Tag};
use larp_overlay::{KeyHint, Limiter, Look, PerfView, Picture, SettingsView, Theme, Vram};
use std::error::Error;
use std::fs;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [theme, scale, percent, folder] = args.as_slice() else { return Err("looks <theme> <scale> <percent> <folder>".into()) };
    let (theme, scale, percent) = (Theme::parse(theme), scale.parse()?, percent.parse()?);
    fs::create_dir_all(folder)?;
    let save = |name: String, picture: Picture| {
        let mut out = format!("{} {}\n", picture.width, picture.height).into_bytes();
        for (p, &a) in picture.pixels.iter().zip(&picture.alpha) {
            out.extend([p[0], p[1], p[2], a]);
        }
        fs::write(Path::new(folder).join(name), out)
    };
    let gib = 1u64 << 30;
    let full = Full {
        gpu_percent: Some(97.0), gpu_mhz: Some(2790.0), gpu_degrees: Some(61.0), gpu_power: Some(88.0),
        cpu: Some(Cpu { own: 46.0, pc: 52.0 }), cpu_mhz: Some(4870.0), cpu_watts: Some(63.0), busiest_thread: Some(71.0),
        ram: Some(12 * gib), ram_reserved: Some(24 * gib), ram_total: 32 * gib, large_pages: Some([gib, 2 * gib]),
        vram: Some(Vram { used: 10 * gib, target: None, budget: 15 * gib, pools: vec![] }),
        pipelines: Pipelines { ready: 25706, making: 0, queued: 0 },
        ..Full::default()
    };
    let view = PerfView {
        fps: Some(58.0), frame_ms: Some(17.2), lows: Some(Lows { one_percent_ms: 22.7, tenth_percent_ms: 27.0, longest_ms: 41.0 }),
        frames_ms: (0..200).map(|i| if i == 90 || i == 170 { 41.0 } else { 17.0 + (i % 5) as f32 * 0.2 }).collect(),
        render: Some(([1708, 960], [2560, 1440])),
        limiter: Some(Limiter { headline: "Limited by GPU".into(), figure: None, tip: None, urgent: true }),
        stutters: Some(3), upscaler: Some("TAAU".into()), about: "VIceH 0.9.2-vh.1, Radeon RX 9060 XT".into(),
        brief: Some(Box::new(Full { gpu_mhz: None, ..full.clone() })),
        ..PerfView::default()
    };
    let all = PerfView { full: Some(Box::new(full)), brief: None, ..view.clone() };
    let setting = |label: &str, control, tag: Option<&str>| Row::Setting(Setting { label: label.into(), control, changed: false, tag: tag.map(Tag::from) });
    let step = |value: &str, index, count| Control::Stepper { value: value.into(), index, count };
    for (name, look) in [("viceh", Look::VICEH), ("marina", Look::MARINA)] {
        for (kind, view, shape) in [("small", &view, Shape::Wide), ("wide", &all, Shape::Wide), ("tall", &all, Shape::Tall)] {
            let percent = if shape == Shape::Tall { 100 } else { look.readable(&theme, percent) };
            save(format!("{name}-{kind}"), view.draw_in(look, shape, &theme, scale, percent))?;
        }
        let solid = look.readable(&theme, percent);
        save(format!("{name}-strip"), view.draw_strip(Strip { width: 1960.0, beside: None }, look, &theme, scale, solid))?;
        save(format!("{name}-strip-all"), view.draw_strip(Strip { width: 2687.0, beside: Some(343.0) }, look, &theme, scale, solid))?;
        let on = look == Look::MARINA;
        let menu = SettingsView {
            version: "VIceH 0.9.2-vh.1".into(),
            tabs: ["Quick", "Graphics", "Display", "Panels", "Controls", "Key bindings", "Controller", "Advanced"].map(String::from).into(),
            tab: 3, limiter: None, fps: Some(58.0), vram: Some(Vram { used: 10 * gib, target: None, budget: 15 * gib, pools: vec![] }),
            rows: vec![
                Row::Heading { title: "Look".into(), note: None, major: false },
                setting("Design", step(if on { "VIceH-Marina" } else { "VIceH" }, on.into(), 3), None),
                setting("Panel colors", step("As in the launcher", 0, 8), None),
                setting("Glass", Control::Switch(on), None),
                setting("Glass blur", step("Medium", 1, 3), None),
                setting("Bent edges", Control::Switch(on), None),
                setting("Light edge", Control::Switch(on), None),
                setting("Round corners", Control::Switch(on), None),
                setting("Slanted shapes", Control::Switch(!on), None),
                setting("Calm accents", Control::Switch(on), None),
                Row::Heading { title: "Overlays".into(), note: None, major: false },
                setting("F9 opacity", Control::Slider { value: "40%".into(), fraction: 0.4 }, None),
                setting("Settings menu key", Control::Key { text: "F10".into(), listening: false }, None),
                setting("Texture cache", Control::Fixed("20 GB".into()), Some("Environment")),
            ],
            selected: 3, scroll: 0.0,
            info: Info { title: "Glass".into(), notice: None, about: "The game shows through F9 and F10 blurred and dimmed, so they can be more transparent and still be read.".into(), facts: vec![("Applies".into(), "Now".into()), ("Default".into(), if on { "On" } else { "Off" }.into())], reset: false },
            status: None, hover: None,
            hints: vec![hint(&["Up", "Down"], "Move"), hint(&["Left", "Right"], "Change"), hint(&["Tab"], "Next page"), hint(&["F10"], "Hide")],
            rail: Some(Rail { look, icons: vec![Icon::Quick, Icon::Graphics, Icon::Display, Icon::Panels, Icon::Mouse, Icon::Keyboard, Icon::Pad, Icon::Sliders], frames_ms: view.frames_ms.clone() }),
        };
        save(format!("{name}-zmenu"), menu.draw_with_opacity(&theme, scale, look.readable(&theme, percent)))?;
    }
    Ok(())
}

fn hint(keys: &[&str], action: &str) -> KeyHint {
    KeyHint { keys: keys.iter().map(|k| (*k).into()).collect(), action: action.into() }
}
