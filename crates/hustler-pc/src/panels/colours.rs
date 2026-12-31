//! The panels' colours: those the launcher named at the start, until it names others while the game runs.
//!
//! The launcher writes them into a small file in the data folder. The panels' thread looks at it once a second, and only while it paints anyway: a
//! game without a panel on it reads nothing. What stood in the file before the game began does not count, the variable does.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use larp_overlay::Theme;

const FILE: &str = "overlay-theme.txt";
/// More than any theme takes. A longer file is not one of the launcher's.
const LONGEST: u64 = 4096;
const EVERY: Duration = Duration::from_secs(1);

pub(super) struct Colours {
    theme: Theme,
    file: PathBuf,
    /// What stood in the file when it was read last.
    seen: Option<String>,
    next: Option<Instant>,
}

impl Colours {
    pub(super) fn new(data: &Path, named: &str) -> Self {
        let file = data.join(FILE);
        Self { theme: Theme::parse(named), seen: read(&file), file, next: None }
    }

    pub(super) fn theme(&self, covers: u32) -> Theme {
        self.theme.for_opacity(covers)
    }

    /// Whether there are others now.
    pub(super) fn changed(&mut self, now: Instant) -> bool {
        if self.next.is_some_and(|next| now < next) {
            return false;
        }
        self.next = Some(now + EVERY);
        // (Not there, or not to be read just now: what is known stays.)
        let Some(text) = read(&self.file).filter(|text| !text.trim().is_empty()) else { return false };
        if self.seen.as_ref() == Some(&text) {
            return false;
        }
        let theme = Theme::parse(&text);
        self.seen = Some(text);
        std::mem::replace(&mut self.theme, theme) != theme
    }
}

fn read(file: &Path) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(file).ok()?.take(LONGEST + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= LONGEST).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_names_other_colours_while_the_game_runs() {
        let data = std::env::temp_dir().join(format!("viceh-colours-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let file = data.join(FILE);
        std::fs::write(&file, "ocean").unwrap();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);

        let mut colours = Colours::new(&data, "vice");
        assert!(!colours.changed(at(0)), "left there by an earlier game");
        assert_eq!(colours.theme(100), Theme::parse("vice"));

        std::fs::write(&file, "paper;accent=#aa4488").unwrap();
        assert!(!colours.changed(start + Duration::from_millis(900)), "not looked at yet");
        assert!(colours.changed(at(1)));
        assert_eq!(colours.theme(100), Theme::parse("paper;accent=#aa4488"));
        assert!(!colours.changed(at(2)), "the same again");

        for not_a_theme in [String::new(), "vice;".repeat(1000)] {
            std::fs::write(&file, not_a_theme).unwrap();
            assert!(!colours.changed(at(3)));
            colours.next = None;
        }
        std::fs::remove_file(&file).unwrap();
        assert!(!colours.changed(at(9)));
        assert_eq!(colours.theme(100), Theme::parse("paper;accent=#aa4488"));
        std::fs::remove_dir_all(&data).unwrap();
    }
}
