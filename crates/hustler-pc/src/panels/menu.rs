//! The player's settings on a panel (F10), with the older program's looks (`larp-overlay`) and its rules: where the choice stands, what a key, a pad or the
//! mouse does to it, and what is to be seen. A value counts when it has stood for a moment, or when the player goes on.
use std::time::{Duration, Instant};

use larp_overlay::pad::PadLook;
use larp_overlay::settings::{Control, Info, Rail, Row, Setting, SettingsView, Status, Target};
use larp_overlay::{KeyHint, Look, Point, Vram};

use super::buttons::{self, Heard, Layout, Listening};
use super::catalog::{self, Item, Kind, RESET_BUTTONS, Tab};
use super::controls;
use crate::settings::Shown;

/// A value stands for so long before it counts: whoever goes through many of them means the last one.
const RESTS: Duration = Duration::from_millis(400);
/// How far one notch of the wheel moves the page.
const NOTCH: f32 = 100.0;

const ESCAPE: u8 = 0x1b;
const DELETE: u8 = 0x2e;

/// What the player wants of the menu, with keys or a pad.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Do {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Back,
    TabBefore,
    TabAfter,
    /// What it usually is.
    Reset,
}

/// What the mouse did, at a place of the panel's.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Mouse {
    Moves,
    Presses,
    LetsGo,
    /// So many notches away from the player.
    Turns(f32),
}

/// Who does what the player chose, so that a test can stand in for it.
pub(super) struct Hands {
    pub(super) options: fn() -> Vec<Shown>,
    pub(super) choose: fn(&'static str, Option<usize>) -> Result<(), String>,
    /// Several options at once.
    pub(super) choose_all: fn(&[(&'static str, Option<usize>)]) -> Result<(), String>,
    pub(super) control: fn(&'static str, Option<usize>) -> Result<(), String>,
    pub(super) bind: fn(&'static str, Bind) -> Result<(), String>,
    /// The next key is for a control, whatever it is; or not any more.
    pub(super) listen: fn(bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Bind {
    Key(u8),
    Nothing,
    Usual,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    Slider(Item),
    Bar,
}

#[derive(Clone, Copy, Default)]
struct Place {
    /// (Rows come and go with what is chosen, so it is not counted by its number.)
    item: Option<Item>,
    scroll: f32,
}

struct Pending {
    item: Item,
    to: usize,
    since: Instant,
}

pub(super) struct Menu {
    hands: Hands,
    options: Vec<Shown>,
    tab: Tab,
    /// The pages there are: the classic design has others.
    tabs: &'static [Tab],
    places: [Place; Tab::ALL.len()],
    /// Another value that nobody knows of yet.
    pending: Option<Pending>,
    listening: Option<&'static str>,
    /// An action waits for a button of a pad.
    button: Option<Listening>,
    /// "Press again to reset".
    armed: bool,
    status: Option<Status>,
    hover: Option<Target>,
    drag: Option<Drag>,
    /// What stands in each row of the view.
    items: Vec<Option<Item>>,
    view: SettingsView,
    /// The page moves so that the chosen row is seen.
    reveal: bool,
    closes: bool,
}

/// Figures in the menu's head.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Head {
    pub(super) fps: Option<f32>,
    pub(super) vram: Option<Vram>,
    /// The design's look, and the last frames' times for it; none: it is the classic one.
    pub(super) look: Option<(Look, Vec<f32>)>,
}

impl Menu {
    pub(super) fn new(hands: Hands, trouble: Option<String>) -> Menu {
        let options = (hands.options)();
        let status = trouble.map(|text| Status { text, problem: true });
        let view = SettingsView {
            version: String::new(),
            tabs: Vec::new(),
            tab: 0,
            limiter: None,
            fps: None,
            vram: None,
            rows: Vec::new(),
            selected: 0,
            scroll: 0.0,
            info: Info::default(),
            status: None,
            hints: Vec::new(),
            hover: None,
            rail: None,
        };
        let places = Default::default();
        Menu {
            hands, options, tab: Tab::Quick, tabs: &Tab::ALL, places, pending: None, listening: None, button: None, armed: false, status, hover: None, drag: None, items: Vec::new(), view,
            reveal: true, closes: false,
        }
    }

    /// It wants to be closed.
    pub(super) fn closes(&self) -> bool {
        self.closes
    }

    /// The next key is for a control.
    pub(super) fn listens(&self) -> bool {
        self.listening.is_some()
    }

    // ---- What the player does ------------------------------------------------------------------------------------------------------------

    pub(super) fn act(&mut self, what: Do, now: Instant) {
        match what {
            Do::Up => self.goes(-1),
            Do::Down => self.goes(1),
            Do::Left => self.steps(-1, now),
            Do::Right => self.steps(1, now),
            Do::Enter => self.press(now),
            Do::Reset => self.reset(),
            Do::TabBefore => self.turns((self.at() + self.tabs.len() - 1) % self.tabs.len()),
            Do::TabAfter => self.turns((self.at() + 1) % self.tabs.len()),
            Do::Back => self.close(),
        }
    }

    /// What was begun counts, and the menu goes.
    pub(super) fn close(&mut self) {
        self.settle();
        self.listen(None);
        self.closes = true;
    }

    /// A key, or a button of the mouse, while a control waits for one.
    pub(super) fn heard(&mut self, vk: u8) {
        let Some(key) = self.listening else { return };
        self.listen(None);
        let to = match vk {
            ESCAPE => return,
            DELETE => Bind::Nothing,
            vk => Bind::Key(vk),
        };
        let done = (self.hands.bind)(key, to);
        self.went(controls::words(key).0, done);
    }

    /// Nobody pressed a key: the control keeps what it has.
    pub(super) fn gives_up(&mut self) {
        self.listen(None);
    }

    /// The mouse, at `at` of the panel, in the measure of its drawing.
    pub(super) fn mouse(&mut self, what: Mouse, at: Point, now: Instant) {
        if let Some(drag) = self.drag {
            match drag {
                Drag::Slider(item) if self.selected() == Some(item) => {
                    let fraction = self.view.slider_fraction(self.view.selected, at);
                    self.slides(fraction, now);
                }
                Drag::Slider(_) => self.drag = None,
                Drag::Bar => self.scrolls(self.view.scroll_at(at)),
            }
            if what == Mouse::LetsGo {
                self.drag = None;
                self.settle();
            }
            return;
        }
        match what {
            Mouse::Turns(notches) => return self.scrolls(self.view.scroll - notches * NOTCH),
            Mouse::LetsGo => return,
            Mouse::Moves | Mouse::Presses => {}
        }
        let target = self.view.target(at);
        // (A whole slider lights up, not a place of it.)
        self.hover = target.map(|t| match t {
            Target::Slider(i, _) => Target::Slider(i, 0.0),
            Target::Scrollbar(_) => Target::Scrollbar(0.0),
            other => other,
        });
        let Some(target) = target.filter(|_| what == Mouse::Presses) else { return };
        if let Target::Row(i) | Target::Previous(i) | Target::Next(i) | Target::Switch(i) | Target::Press(i) | Target::Slider(i, _) = target {
            let Some(item) = self.items.get(i).copied().flatten() else { return };
            if !self.selects(item) {
                return;
            }
        }
        match target {
            Target::Row(_) => {}
            Target::Tab(tab) => self.turns(tab),
            Target::Close => self.close(),
            Target::Previous(_) => self.steps(-1, now),
            Target::Next(_) => self.steps(1, now),
            Target::Press(_) | Target::Switch(_) => self.press(now),
            Target::Reset => self.reset(),
            Target::Slider(_, fraction) => {
                self.drag = self.selected().map(Drag::Slider);
                self.slides(fraction, now);
            }
            Target::Scrollbar(to) => {
                self.drag = Some(Drag::Bar);
                self.scrolls(to);
            }
        }
    }

    /// An action waits for a button: the pads are its own until then.
    pub(super) fn waits_for_button(&self) -> bool {
        self.button.is_some()
    }

    pub(super) fn no_button(&mut self) {
        self.button = None;
    }

    /// The buttons that are down on the pads while an action waits for one.
    pub(super) fn buttons(&mut self, held: u16, now: Instant) {
        let Some(l) = &mut self.button else { return };
        let row = l.row;
        match l.hears(held, now) {
            Heard::Nothing => {}
            Heard::TooLate => self.button = None,
            Heard::Button(at) => {
                self.button = None;
                if let Some(a) = buttons::action(row) {
                    self.lays(&format!("{}: {}", a.words.label, hustler_input::remap::name(at)), |l| l.with(a, at));
                }
            }
        }
    }

    /// The pads' buttons lie another way from now on.
    fn lays(&mut self, label: &str, how: impl FnOnce(Layout) -> Layout) {
        let now = Layout::of(&self.options);
        let to = how(now.clone());
        let changes = now.changes(&to, &self.options);
        let done = if changes.is_empty() { Ok(()) } else { (self.hands.choose_all)(&changes) };
        self.went(label, done);
    }

    // ---- Where the choice stands ---------------------------------------------------------------------------------------------------------

    fn selected(&self) -> Option<Item> {
        self.places[self.tab as usize].item
    }

    /// False: the last change was not kept, and its message stays.
    fn selects(&mut self, item: Item) -> bool {
        if self.selected() == Some(item) {
            return true;
        }
        self.leaves();
        if !self.settle() {
            return false;
        }
        self.places[self.tab as usize].item = Some(item);
        true
    }

    fn goes(&mut self, by: isize) {
        let rows: Vec<_> = self.items.iter().copied().flatten().collect();
        let Some(at) = rows.iter().position(|&i| Some(i) == self.selected()) else { return };
        let to = at.saturating_add_signed(by).min(rows.len() - 1);
        self.selects(rows[to]);
        self.reveal = true;
    }

    /// Which of the pages is open.
    fn at(&self) -> usize {
        self.tabs.iter().position(|&t| t == self.tab).unwrap_or_default()
    }

    fn turns(&mut self, tab: usize) {
        let Some(&tab) = self.tabs.get(tab).filter(|&&tab| tab != self.tab) else { return };
        self.leaves();
        if self.settle() {
            self.tab = tab;
            self.hover = None;
        }
    }

    fn leaves(&mut self) {
        (self.status, self.armed, self.drag) = (None, false, None);
        self.listen(None);
    }

    fn scrolls(&mut self, to: f32) {
        self.places[self.tab as usize].scroll = to.clamp(0.0, self.view.scroll_most());
        self.hover = None;
    }

    // ---- What becomes of a value ---------------------------------------------------------------------------------------------------------

    fn option(&self, key: &str) -> Option<&Shown> {
        self.options.iter().find(|o| o.def.key == key)
    }

    fn waiting(&self, item: Item) -> Option<usize> {
        self.pending.as_ref().filter(|p| p.item == item).map(|p| p.to)
    }

    /// The value an option has, with what nobody knows of yet.
    fn value(&self, o: &Shown) -> Option<f64> {
        if let Some((v, _)) = o.fixed {
            return Some(v);
        }
        self.waiting(Item::Option(o.def.key)).or(o.pick).map(|i| o.def.choices[i].value).or(o.usual)
    }

    /// The choices in the order they are gone through, and which one it is.
    fn choices(&self, o: &Shown) -> (Vec<usize>, Option<usize>) {
        let now = self.value(o);
        let taken = |i: usize| self.taken(o, o.def.choices[i].value) && now != Some(o.def.choices[i].value);
        let offered = |i: usize| crate::settings::offers(o.def.key, o.def.choices[i].value);
        let order: Vec<_> = catalog::order(o.def).into_iter().filter(|&i| !taken(i) && offered(i)).collect();
        let far = |i: usize, v: f64| (o.def.choices[i].value - v).abs();
        let at = now.and_then(|v| (0..order.len()).min_by(|&a, &b| far(order[a], v).total_cmp(&far(order[b], v))));
        (order, at)
    }

    /// Another panel has this key.
    fn taken(&self, o: &Shown, vk: f64) -> bool {
        use larp_game::settings::Target::PanelKey;
        let others = || self.options.iter().filter(|p| p.def.key != o.def.key && matches!(p.def.target, PanelKey(_)));
        matches!(o.def.target, PanelKey(_)) && vk != 0.0 && others().any(|p| self.value(p) == Some(vk))
    }

    /// How many values there are to go through, which one it is, and what each of them is for the file.
    fn ladder(&self, item: Item) -> Option<(usize, Option<usize>, Vec<usize>)> {
        match item {
            Item::Option(key) => {
                let o = self.option(key).filter(|o| o.fixed.is_none() && catalog::kind(o.def) != Kind::Fixed)?;
                let (order, at) = self.choices(o);
                Some((order.len(), at, order))
            }
            Item::Control(key) => {
                let (n, now) = controls::steps(key);
                (n > 0).then(|| (n, Some(self.waiting(item).unwrap_or(now)), (0..n).collect()))
            }
            Item::Pad(_) => None,
        }
    }

    fn gets(&mut self, item: Item, to: usize, now: Instant) {
        self.pending = Some(Pending { item, to, since: now });
        self.status = None;
    }

    fn steps(&mut self, by: isize, now: Instant) {
        let Some(item) = self.selected() else { return };
        let Some((n, at, order)) = self.ladder(item).filter(|l| l.0 > 0) else { return };
        let to = at.map_or(0, |at| at.saturating_add_signed(by).min(n - 1));
        if at != Some(to) {
            self.gets(item, order[to], now);
        }
    }

    fn slides(&mut self, fraction: f32, now: Instant) {
        let Some(item) = self.selected() else { return };
        let Some((n, at, order)) = self.ladder(item).filter(|l| l.0 > 0) else { return };
        let to = (fraction.clamp(0.0, 1.0) * (n - 1) as f32).round() as usize;
        if at != Some(to) {
            self.gets(item, order[to], now);
        }
    }

    fn press(&mut self, now: Instant) {
        let Some(item) = self.selected() else { return };
        match item {
            Item::Control(controls::RESET) => {
                if self.armed {
                    let done = (self.hands.control)(controls::RESET, None);
                    self.went("Mouse and keyboard", done);
                }
                self.armed = !self.armed;
            }
            Item::Pad(RESET_BUTTONS) => {
                if self.armed {
                    self.lays("Controller buttons", |_| Layout::plain());
                }
                self.armed = !self.armed;
            }
            Item::Pad(at) => {
                self.status = None;
                self.listen(None);
                self.button = Some(Listening::new(at, now));
            }
            Item::Control(key) if controls::is_key(key) => {
                self.status = None;
                self.listen(Some(key));
            }
            // (A switch turns over. Of anything else the arrows choose.)
            _ => {
                if let Some((2, at, order)) = self.ladder(item)
                    && self.is_switch(item)
                {
                    self.gets(item, order[usize::from(at == Some(0))], now);
                }
            }
        }
    }

    fn is_switch(&self, item: Item) -> bool {
        match item {
            Item::Option(key) => self.option(key).is_some_and(|o| catalog::kind(o.def) == Kind::Switch),
            Item::Control(key) => matches!(controls::control(key, None, false), Control::Switch(_)),
            Item::Pad(_) => false,
        }
    }

    /// What it usually is.
    fn reset(&mut self) {
        self.pending = None;
        match self.selected() {
            Some(Item::Option(key)) if self.option(key).is_some_and(|o| o.fixed.is_none()) => _ = self.keep(Item::Option(key), None),
            Some(Item::Control(key)) if controls::is_key(key) => {
                let done = (self.hands.bind)(key, Bind::Usual);
                self.went(controls::words(key).0, done);
            }
            Some(Item::Pad(at)) => {
                if let Some(a) = buttons::action(at) {
                    self.lays(a.words.label, |l| l.without(a));
                }
            }
            Some(Item::Control(key)) if key != controls::RESET => _ = self.keep(Item::Control(key), None),
            _ => {}
        }
    }

    fn listen(&mut self, to: Option<&'static str>) {
        self.button = None;
        if self.listening != to {
            self.listening = to;
            (self.hands.listen)(to.is_some());
        }
    }

    /// The value that nobody knows of yet counts, if it has stood long enough.
    pub(super) fn due(&mut self, now: Instant) -> bool {
        let due = self.drag.is_none() && self.pending.as_ref().is_some_and(|p| now.saturating_duration_since(p.since) >= RESTS);
        due && {
            self.settle();
            true
        }
    }

    /// ... or at once. False: it was not kept.
    fn settle(&mut self) -> bool {
        self.pending.take().is_none_or(|p| self.keep(p.item, Some(p.to)))
    }

    fn keep(&mut self, item: Item, to: Option<usize>) -> bool {
        let (label, done) = match item {
            Item::Option(key) => (catalog::words(key).0, (self.hands.choose)(key, to)),
            Item::Control(key) => (controls::words(key).0, (self.hands.control)(key, to)),
            // (It has no values to go through.)
            Item::Pad(_) => return true,
        };
        self.went(label, done)
    }

    fn went(&mut self, label: &str, done: Result<(), String>) -> bool {
        self.options = (self.hands.options)();
        let kept = done.is_ok();
        self.status = Some(match done {
            Ok(()) => Status { text: format!("{label} saved."), problem: false },
            Err(why) => {
                tracing::warn!("panels: {label}: {why}");
                Status { text: format!("{label}: {why}"), problem: true }
            }
        });
        kept
    }

    // ---- What is seen --------------------------------------------------------------------------------------------------------------------

    /// The panel as it was last looked at.
    pub(super) fn view(&self) -> &SettingsView {
        &self.view
    }

    /// The panel as it is now; none: it looks as it did.
    pub(super) fn look(&mut self, version: &str, menu_key: &str, head: &Head) -> Option<&SettingsView> {
        let view = self.build(version, menu_key, head);
        if view == self.view {
            return None;
        }
        self.view = view;
        Some(&self.view)
    }

    fn there(&self, item: Item) -> bool {
        let Item::Option(key) = item else { return true };
        let value = |k: &str| self.option(k).and_then(|o| self.value(o)).unwrap_or_default();
        self.option(key).is_some() && catalog::relevant(key, &value)
    }

    fn build(&mut self, version: &str, menu_key: &str, head: &Head) -> SettingsView {
        let (mut rows, mut items) = (Vec::new(), Vec::new());
        let classic = head.look.is_none();
        self.tabs = if classic { &Tab::CLASSIC } else { &Tab::ALL };
        if !self.tabs.contains(&self.tab) {
            // (The classic design has the panels' options on this one.)
            self.tab = if self.tab == Tab::Panels { Tab::Display } else { self.tabs[0] };
            self.reveal = true;
        }
        for sheet in catalog::sheets(self.tab, classic) {
            let there: Vec<_> = sheet.items.iter().copied().filter(|&i| self.there(i)).collect();
            if there.is_empty() && !sheet.major {
                continue;
            }
            rows.push(Row::Heading { title: sheet.title.into(), note: sheet.note.map(str::to_owned), major: sheet.major });
            items.push(None);
            rows.extend(there.iter().map(|&i| Row::Setting(self.row(i))));
            items.extend(there.into_iter().map(Some));
        }
        let at = |item: Item| items.iter().position(|&i| i == Some(item));
        let selected = self.selected().and_then(at).or_else(|| items.iter().position(Option::is_some)).unwrap_or_default();
        let item = items.get(selected).copied().flatten();
        self.places[self.tab as usize].item = item;
        self.items = items;
        let mut view = SettingsView {
            version: version.into(),
            tabs: self.tabs.iter().map(|t| t.name().to_owned()).collect(),
            tab: self.at(),
            limiter: None,
            fps: head.fps,
            vram: head.vram.clone(),
            selected,
            scroll: self.places[self.tab as usize].scroll,
            info: item.map(|i| self.info(i)).unwrap_or_default(),
            status: self.status.clone().or_else(|| item.and_then(|i| self.says(i))),
            hints: self.hints(menu_key),
            hover: self.hover,
            rows,
            rail: head.look.as_ref().map(|(look, frames)| Rail { look: *look, icons: self.tabs.iter().map(|t| t.icon()).collect(), frames_ms: frames.clone() }),
        };
        view.scroll = view.scroll.min(view.scroll_most());
        if std::mem::take(&mut self.reveal) && item.is_some() {
            view.scroll = view.scroll_to(selected);
        }
        self.places[self.tab as usize].scroll = view.scroll;
        view
    }

    fn hints(&self, menu_key: &str) -> Vec<KeyHint> {
        let hint = |keys: &[&str], action: &str| KeyHint { keys: keys.iter().map(|k| (*k).into()).collect(), action: action.into() };
        if self.button.is_some() {
            return vec![hint(&["Esc"], "Cancel")];
        }
        if self.listens() {
            return vec![hint(&["Esc"], "Cancel"), hint(&["Delete"], "Clear"), hint(&[menu_key], "Hide")];
        }
        vec![hint(&["↑", "↓"], "Move"), hint(&["←", "→"], "Change"), hint(&["Tab"], "Next tab"), hint(&[menu_key], "Hide")]
    }

    /// A value in the menu's words.
    fn text(o: &Shown, value: Option<f64>) -> String {
        let Some(v) = value else { return "Game".into() };
        match o.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
            Some(c) => catalog::choice(o.def.key, c.text).into_owned(),
            None => format!("{}", (v * 1000.0).round() / 1000.0),
        }
    }

    fn row(&self, item: Item) -> Setting {
        match item {
            Item::Option(key) => self.option_row(key),
            Item::Pad(at) => {
                let label = catalog::pad_words(at).0.into();
                let Some(a) = buttons::action(at) else {
                    let text = if self.armed { "Press again to reset" } else { "Reset" };
                    return Setting { label, control: Control::Button(text.into()), tag: None, changed: false };
                };
                let layout = Layout::of(&self.options);
                let look = if hustler_input::playstation_pad() { PadLook::PlayStation } else { PadLook::Xbox };
                let listening = self.button.as_ref().is_some_and(|l| l.row == at);
                Setting { label, control: Control::Pad { buttons: layout.on(a), look, listening }, changed: layout.moved(a), tag: None }
            }
            Item::Control(controls::RESET) => {
                let text = if self.armed { "Press again to reset" } else { "Reset" };
                Setting { label: controls::words(controls::RESET).0.into(), control: Control::Button(text.into()), tag: None, changed: false }
            }
            Item::Control(key) => Setting {
                label: controls::words(key).0.into(),
                control: controls::control(key, self.waiting(item), self.listening == Some(key)),
                changed: !controls::is_usual(key),
                tag: (controls::waits(item) && self.waiting(item).is_some()).then(|| "Next start".into()),
            },
        }
    }

    fn option_row(&self, key: &'static str) -> Setting {
        let o = self.option(key).expect("a row is only made for an option that is there");
        let value = self.value(o);
        let text = Self::text(o, value);
        let (order, at) = self.choices(o);
        let (index, count) = (at.unwrap_or_default(), order.len());
        let control = match catalog::kind(o.def) {
            _ if o.fixed.is_some() => Control::Fixed(text),
            Kind::Fixed => Control::Fixed(text),
            Kind::Switch => Control::Switch(value.is_some_and(|v| v != 0.0)),
            Kind::Slider => Control::Slider { value: text, fraction: index as f32 / count.saturating_sub(1).max(1) as f32 },
            Kind::Stepper => Control::Stepper { value: text, index, count },
        };
        let waits = o.until_then.is_some() || self.waiting(Item::Option(key)).is_some() && matches!(o.when, larp_game::settings::When::Start(_));
        let tag = match o.fixed {
            Some(_) if !o.def.at_launch() => Some("Environment".into()),
            _ => waits.then(|| "Next start".into()),
        };
        let chosen = self.waiting(Item::Option(key)).or(o.pick).map(|i| o.def.choices[i].value);
        let changed = o.fixed.is_none() && chosen.is_some_and(|v| o.usual.is_none_or(|u| (u - v).abs() >= 1e-4));
        Setting { label: catalog::words(key).0.into(), control, changed, tag }
    }

    fn info(&self, item: Item) -> Info {
        use larp_game::settings::When;
        let (title, about, applies, usual, reset) = match item {
            Item::Option(key) => {
                let o = self.option(key).expect("as for its row");
                let (label, about) = catalog::words(key);
                if let Some((_, by)) = o.fixed {
                    let about = if o.def.at_launch() { about.into() } else { format!("{about} The environment variable {by} fixes this value.") };
                    return Info { title: label.into(), about, ..Info::default() };
                }
                let applies = match o.when {
                    When::Now => "Now",
                    When::Reset => "Now, the picture resets once",
                    When::Start(_) => "Next start",
                };
                let chosen = o.pick.is_some() || self.waiting(item).is_some();
                (label, about, applies, Self::text(o, o.usual), chosen)
            }
            Item::Pad(at) => {
                let (label, about) = catalog::pad_words(at);
                let Some(a) = buttons::action(at) else {
                    return Info { title: label.into(), about: about.into(), ..Info::default() };
                };
                let usual = hustler_input::remap::name(a.button).to_owned();
                (label, about, "Now", usual, Layout::of(&self.options).moved(a))
            }
            Item::Control(controls::RESET) => {
                let (label, about) = controls::words(controls::RESET);
                return Info { title: label.into(), about: about.into(), ..Info::default() };
            }
            Item::Control(key) => {
                let (label, about) = controls::words(key);
                let chosen = self.waiting(item).is_some() || !controls::is_usual(key);
                (label, about, if controls::waits(item) { "Next start" } else { "Now" }, controls::usual(key), chosen)
            }
        };
        let facts = vec![("Applies".into(), applies.into()), ("Default".into(), usual)];
        let notice = match item {
            Item::Option(key) => self.option(key).and_then(|o| crate::settings::missing(key, self.value(o)?)),
            _ => None,
        };
        Info { title: title.into(), notice, about: about.into(), facts, reset }
    }

    /// What there is to say of a row while nothing has happened.
    fn says(&self, item: Item) -> Option<Status> {
        let text = match item {
            Item::Control(_) if self.listens() => "Press a key or Mouse1 to Mouse5.".into(),
            Item::Pad(_) if self.button.is_some() => "Press a controller button within 5 seconds. Esc cancels.".into(),
            Item::Control(_) | Item::Pad(_) => return None,
            Item::Option(key) => {
                let o = self.option(key)?;
                format!("This run: {}", Self::text(o, o.until_then?))
            }
        };
        Some(Status { text, problem: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_game::settings::{SETTINGS, When};
    use std::cell::RefCell;

    thread_local! {
        static PICKS: RefCell<Vec<(&'static str, Option<usize>)>> = const { RefCell::new(Vec::new()) };
        static FAILS: RefCell<bool> = const { RefCell::new(false) };
        static BOUND: RefCell<Vec<(&'static str, Bind)>> = const { RefCell::new(Vec::new()) };
    }

    const KEYS: [&str; 6] = ["draw_scale", "motion_blur", "texture_detail", "menu_key", "panel_key", "anisotropic_filtering"];

    fn options() -> Vec<Shown> {
        let usual = |key: &str| match key {
            "menu_key" => 0x79 as f64,
            "panel_key" => 0x78 as f64,
            "texture_detail" => 0.0,
            _ => 1.0,
        };
        let picked = |key: &str| PICKS.with_borrow(|p| p.iter().rev().find(|(k, _)| *k == key).and_then(|(_, i)| *i));
        let of = |key| SETTINGS.iter().find(|s| s.key == key).unwrap();
        KEYS.iter()
            .map(|&key| {
                let (def, pick) = (of(key), picked(key));
                let until_then = (pick.is_some() && matches!(def.when, When::Start(_))).then_some(Some(usual(key)));
                Shown { def, usual: Some(usual(key)), pick, fixed: None, until_then, when: def.when }
            })
            .collect()
    }

    fn menu() -> Menu {
        PICKS.with_borrow_mut(Vec::clear);
        BOUND.with_borrow_mut(Vec::clear);
        FAILS.set(false);
        let choose = |key, to| {
            if FAILS.with_borrow(|f| *f) {
                return Err("the file is somebody else's".into());
            }
            PICKS.with_borrow_mut(|p| p.push((key, to)));
            Ok(())
        };
        let bind = |key, to| {
            BOUND.with_borrow_mut(|b| b.push((key, to)));
            Ok(())
        };
        let mut m = Menu::new(Hands { options, choose, control: |_, _| Ok(()), bind, listen: |_| {}, choose_all: |_| Ok(()) }, None);
        m.look("1", "F10", &Head::default());
        m
    }

    fn look(m: &mut Menu) -> SettingsView {
        m.look("1", "F10", &Head::default());
        m.view.clone()
    }

    fn goes_to(m: &mut Menu, item: Item) {
        look(m);
        assert!(m.items.contains(&Some(item)), "{item:?} has no row");
        m.selects(item);
        look(m);
    }

    fn shown(m: &mut Menu, item: Item) -> Setting {
        let view = look(m);
        let at = m.items.iter().position(|&i| i == Some(item)).unwrap();
        let Row::Setting(s) = &view.rows[at] else { panic!("a heading") };
        s.clone()
    }

    #[test]
    fn a_value_counts_when_it_has_stood_for_a_moment() {
        let (mut m, t) = (menu(), Instant::now());
        let item = Item::Option("draw_scale");
        goes_to(&mut m, item);
        let first = shown(&mut m, item);
        m.act(Do::Left, t);
        m.act(Do::Left, t);
        assert_ne!(shown(&mut m, item).control, first.control, "it is seen at once");
        assert!(!m.due(t + Duration::from_millis(100)));
        assert_eq!(PICKS.with_borrow(Vec::len), 0);
        assert!(m.due(t + RESTS));
        assert_eq!(PICKS.with_borrow(Vec::len), 1, "the last one alone");
        assert!(shown(&mut m, item).changed && look(&mut m).info.reset);
        m.act(Do::Reset, t);
        assert_eq!(PICKS.with_borrow(|p| p[1]), ("draw_scale", None));
        assert!(!shown(&mut m, item).changed);
    }

    #[test]
    fn a_switch_turns_over_and_what_goes_on_keeps_it() {
        let (mut m, t) = (menu(), Instant::now());
        goes_to(&mut m, Item::Option("motion_blur"));
        assert_eq!(shown(&mut m, Item::Option("motion_blur")).control, Control::Switch(true));
        m.act(Do::Enter, t);
        // (Up: it is the last row of this menu.)
        m.act(Do::Up, t);
        assert_eq!(PICKS.with_borrow(|p| p[0].0), "motion_blur");
        assert_eq!(shown(&mut m, Item::Option("motion_blur")).control, Control::Switch(false));
    }

    #[test]
    fn what_cannot_be_kept_is_said_and_the_player_stays() {
        let (mut m, t) = (menu(), Instant::now());
        let item = Item::Option("motion_blur");
        goes_to(&mut m, item);
        FAILS.set(true);
        m.act(Do::Enter, t);
        // (Up: it is the last row of this menu.)
        m.act(Do::Up, t);
        assert_eq!(m.selected(), Some(item));
        assert!(look(&mut m).status.is_some_and(|s| s.problem && s.text.contains("somebody else's")));
    }

    #[test]
    fn what_waits_for_the_next_start_says_so() {
        let (mut m, t) = (menu(), Instant::now());
        let item = Item::Option("anisotropic_filtering");
        goes_to(&mut m, item);
        m.act(Do::Enter, t);
        assert!(m.due(t + RESTS));
        assert_eq!(shown(&mut m, item).tag, Some("Next start".into()));
        m.status = None;
        assert_eq!(look(&mut m).status.map(|s| s.text), Some("This run: On".into()));
    }

    #[test]
    fn two_panels_never_get_one_key() {
        let mut m = menu();
        m.turns(1);
        goes_to(&mut m, Item::Option("menu_key"));
        let o = m.option("menu_key").unwrap();
        let keys: Vec<_> = m.choices(o).0.iter().map(|&i| o.def.choices[i].value).collect();
        assert!(keys.contains(&(0x79 as f64)) && !keys.contains(&(0x78 as f64)), "{keys:?}");
    }

    #[test]
    fn a_control_waits_for_a_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.turns(3);
        goes_to(&mut m, Item::Control("Horn"));
        m.act(Do::Enter, t);
        assert!(m.listens() && look(&mut m).hints[0].action == "Cancel");
        m.heard(ESCAPE);
        assert!(!m.listens() && BOUND.with_borrow(Vec::is_empty));
        for (vk, to) in [(b'B', Bind::Key(b'B')), (DELETE, Bind::Nothing)] {
            m.act(Do::Enter, t);
            m.heard(vk);
            assert_eq!(BOUND.with_borrow(|b| *b.last().unwrap()), ("Horn", to));
        }
        m.act(Do::Reset, t);
        assert_eq!(BOUND.with_borrow(|b| *b.last().unwrap()), ("Horn", Bind::Usual));
    }

    #[test]
    fn a_design_with_a_look_has_its_own_pages() {
        let mut m = menu();
        let head = Head { look: Some((Look::MARINA, vec![16.0; 9])), ..Head::default() };
        m.look("1", "F10", &head);
        assert_eq!((m.view.tabs.len(), m.view.rail.as_ref().map(|r| r.icons.len())), (8, Some(8)));
        m.turns(3);
        m.look("1", "F10", &head);
        assert_eq!((m.tab, m.view.tab), (Tab::Panels, 3));
        assert!(m.items.contains(&Some(Item::Option("panel_key"))));
        // Whoever goes back to the classic one stays with the same options.
        m.look("1", "F10", &Head::default());
        assert_eq!((m.tab, m.view.tab, m.view.tabs.len()), (Tab::Display, 1, 6));
    }

    /// Every place of the panel is pressed once: nothing of it may fall over, and the close button closes.
    #[test]
    fn the_mouse_finds_what_it_points_at() {
        let (mut m, t) = (menu(), Instant::now());
        let size = larp_overlay::settings::SIZE;
        let mut met = std::collections::HashSet::new();
        for y in (0..size.height as i32).step_by(9) {
            for x in (0..size.width as i32).step_by(9) {
                let at = Point::new(x as f32, y as f32);
                look(&mut m);
                let target = m.view.target(at);
                m.mouse(Mouse::Moves, at, t);
                if let Some(target) = target {
                    met.insert(std::mem::discriminant(&target));
                    // (Pressed, the tabs would lead to pages this menu has no rows for.)
                    if !matches!(target, Target::Close | Target::Tab(_)) {
                        m.mouse(Mouse::Presses, at, t);
                        m.mouse(Mouse::LetsGo, at, t);
                        assert!(!m.closes());
                    }
                }
            }
        }
        assert!(met.len() >= 6, "{}", met.len());
        m.mouse(Mouse::Turns(-3.0), Point::new(200.0, 300.0), t);
        let close = (0..size.width as i32).flat_map(|x| (0..120).map(move |y| Point::new(x as f32, y as f32)));
        let at = close.into_iter().find(|&at| m.view.target(at) == Some(Target::Close)).expect("a close button");
        m.mouse(Mouse::Presses, at, t);
        assert!(m.closes());
    }
}
