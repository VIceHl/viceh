// SPDX-License-Identifier: GPL-3.0-or-later
//! Another source of finished programs beside the player's copy: a folder of `<hash>.<stage>.dxil` files with the tables written for
//! them (`.views`, `.cbvs`, `.srvs`, `.tsrvs`, `.tuavs`, `.interface`), laid out as vodka-continued ships its `shader-replace` folder
//! (https://git.gtahub.st/ClemEsBot1/vodka-continued). A program of the source is taken in place of the translation only per program,
//! never as a whole pack, and only when the rule here allows it ([`Choice::verdict`]) and its checks in `pack.rs` pass.
//!
//! The rule is this renderer's, not the folder's: [`LIST`] names programs players have seen spoil the picture (never taken) or seen
//! work (taken). A program it does not name is taken as experimental, and the report counts it so.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::sidecar::Files;

/// The list of programs of other sources, as players have seen them with this renderer.
pub const LIST: &str = include_str!("../data/shader-list.txt");

/// The pack's stage numbers (`pack.rs`) of the stage names a source uses in its file names.
const STAGES: [(&str, u8); 4] = [("vertex", 1), ("pixel", 2), ("compute", 3), ("mesh", 4)];

pub fn stage_name(stage: u8) -> Option<&'static str> {
    STAGES.iter().find(|(_, s)| *s == stage).map(|(n, _)| *n)
}

/// One program of a source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub code: Vec<u8>,
    pub files: Files,
    /// For a program that does not translate: the interface made from the console's layout and this file.
    pub interface: Option<String>,
    /// Of its code and all its files: a program of another content is another program to the cache.
    pub identity: [u8; 32],
    /// The same for the list ([`Status::Good`]): of what the renderer uses of it, whoever wrote the comments of the tables ([`content`]).
    pub content: String,
}

/// The first 32 hex digits of the BLAKE3 hash of a program's code and tables, the tables without comments, blank lines and line ends.
fn content(code: &[u8], tables: &[(&str, &Option<String>)]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(&(code.len() as u64).to_le_bytes());
    h.update(code);
    for (name, text) in tables {
        let Some(text) = text else { continue };
        h.update(name.as_bytes());
        h.update(b"\n");
        for line in text.lines() {
            let words = line.split('#').next().unwrap_or_default().split_whitespace().collect::<Vec<_>>();
            if !words.is_empty() {
                h.update(words.join(" ").as_bytes());
                h.update(b"\n");
            }
        }
    }
    h.finalize().to_hex()[..32].to_owned()
}

impl Item {
    /// A ray program: it traces with ray queries and says so in its `.views` file.
    pub fn rays(&self) -> bool {
        self.files.views.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An installed vodka-continued build: `vodka-continued.exe` beside the folder.
    VodkaContinued,
    /// Any other folder of the same layout, such as the reserve folder this project keeps.
    Folder,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::VodkaContinued => "vodka-continued",
            Kind::Folder => "folder",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Source {
    pub kind: Kind,
    /// The folder the programs were read from.
    pub folder: PathBuf,
    /// By hash and pack stage.
    pub items: BTreeMap<(u64, u8), Item>,
}

/// The tables of a program, by the extension of their file.
const TABLES: [&str; 6] = ["views", "cbvs", "srvs", "tsrvs", "tuavs", "interface"];

/// `<16 hex digits>.<stage>.<extension>`.
fn parse_name(name: &str) -> Option<(u64, u8, &str)> {
    let mut parts = name.splitn(3, '.');
    let (hash, stage, extension) = (parts.next()?, parts.next()?, parts.next()?);
    if hash.len() != 16 {
        return None;
    }
    let hash = u64::from_str_radix(hash, 16).ok()?;
    let stage = STAGES.iter().find(|(n, _)| *n == stage)?.1;
    Some((hash, stage, extension))
}

impl Source {
    /// Reads the programs of `folder`: an install folder with `shader-replace` in it, or that folder itself. Subfolders (such as
    /// vodka-continued's `nvidia-od`, other code for some cards) are not read. A table without its program is passed over.
    pub fn read(folder: &Path) -> Result<Source, String> {
        let inner = folder.join("shader-replace");
        let programs = if inner.is_dir() { inner } else { folder.to_path_buf() };
        let install = if programs == folder { folder.parent().unwrap_or(folder) } else { folder };
        let kind = if install.join("vodka-continued.exe").is_file() || folder.join("vodka-continued.exe").is_file() { Kind::VodkaContinued } else { Kind::Folder };
        let entries = std::fs::read_dir(&programs).map_err(|e| format!("{}: {e}", programs.display()))?;
        let mut codes = BTreeMap::new();
        let mut tables: BTreeMap<(u64, u8), BTreeMap<String, String>> = BTreeMap::new();
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", programs.display()))?;
            if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some((hash, stage, extension)) = parse_name(&name) else { continue };
            let path = entry.path();
            if extension == "dxil" {
                codes.insert((hash, stage), std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?);
            } else if TABLES.contains(&extension) {
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                tables.entry((hash, stage)).or_default().insert(extension.to_owned(), text);
            }
        }
        if codes.is_empty() {
            return Err(format!("{} holds no programs (<hash>.<stage>.dxil)", programs.display()));
        }
        let items = codes
            .into_iter()
            .map(|(key, code)| {
                let mut of = tables.remove(&key).unwrap_or_default();
                let files = Files { views: of.remove("views"), cbvs: of.remove("cbvs"), srvs: of.remove("srvs"), tsrvs: of.remove("tsrvs"), tuavs: of.remove("tuavs") };
                let interface = of.remove("interface");
                let mut h = blake3::Hasher::new();
                h.update(&key.0.to_le_bytes());
                h.update(&[key.1]);
                h.update(&(code.len() as u64).to_le_bytes());
                h.update(&code);
                let tables = [("views", &files.views), ("cbvs", &files.cbvs), ("srvs", &files.srvs), ("tsrvs", &files.tsrvs), ("tuavs", &files.tuavs), ("interface", &interface)];
                let content = content(&code, &tables);
                for (name, text) in tables {
                    if let Some(text) = text {
                        h.update(name.as_bytes());
                        h.update(&(text.len() as u64).to_le_bytes());
                        h.update(text.as_bytes());
                    }
                }
                (key, Item { code, files, interface, identity: *h.finalize().as_bytes(), content })
            })
            .collect();
        Ok(Source { kind, folder: programs, items })
    }
}

/// How much of a source is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// The ray programs alone (those with a `.views` file). The usual choice.
    Rays,
    /// Every program of the source this renderer can use.
    Everything,
}

impl Use {
    pub fn parse(word: &str) -> Result<Use, String> {
        match word {
            "rays" => Ok(Use::Rays),
            "everything" => Ok(Use::Everything),
            _ => Err(format!("--shaders-use: rays or everything, not {word}")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Use::Rays => "rays",
            Use::Everything => "everything",
        }
    }
}

/// Who made the card, as the list tells cards apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Amd,
    Nvidia,
    Intel,
    Other,
}

impl Family {
    pub fn of_vendor(vendor: u32) -> Family {
        match vendor {
            0x1002 => Family::Amd,
            0x10de => Family::Nvidia,
            0x8086 => Family::Intel,
            _ => Family::Other,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Family::Amd => "amd",
            Family::Nvidia => "nvidia",
            Family::Intel => "intel",
            Family::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Whatever its content.
    Bad,
    /// With this content ([`Item::content`]) and no other: a program somebody changed under the same name is experimental.
    Good(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub hash: u64,
    pub stage: u8,
    pub status: Status,
    /// `None` for any card.
    pub family: Option<String>,
    pub reason: String,
}

/// The lines of a list in [`LIST`]'s format. An error names the first line that is not one.
pub fn parse_list(text: &str) -> Result<Vec<Line>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || format!("shader list line {}: {line}", n + 1);
        let mut words = line.split_whitespace();
        let (Some(hash), Some(stage), Some(status), Some(family)) = (words.next(), words.next(), words.next(), words.next()) else { return Err(bad()) };
        let reason = words.collect::<Vec<_>>().join(" ");
        let (Some((hash, stage, _)), true) = (parse_name(&format!("{hash}.{stage}.x")), !reason.is_empty()) else { return Err(bad()) };
        let status = match status {
            "bad" => Status::Bad,
            _ => match status.strip_prefix("good:") {
                Some(of) if of.len() == 32 && of.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) => Status::Good(of.to_owned()),
                _ => return Err(bad()),
            },
        };
        let family = match family {
            "any" => None,
            "amd" | "nvidia" | "intel" => Some(family.to_owned()),
            _ => return Err(bad()),
        };
        out.push(Line { hash, stage, status, family, reason });
    }
    Ok(out)
}

/// Programs named on the command line (`--only`, `--not`): hashes of 16 hex digits, by commas.
pub fn parse_hashes(text: &str) -> Result<BTreeSet<u64>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(|h| if h.len() == 16 { u64::from_str_radix(h, 16).map_err(|_| format!("not a program hash: {h}")) } else { Err(format!("not a program hash: {h}")) })
        .collect()
}

/// What becomes of a program of the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Taken, if its checks pass. `experimental`: the list does not know it.
    Take { experimental: bool },
    /// Not taken: the list says it spoils the picture.
    KnownBad(String),
    /// Not taken: `--only` or `--not` leaves it out.
    LeftOut,
}

/// A source and how it is used.
#[derive(Clone, Debug)]
pub struct Choice {
    pub source: Source,
    pub use_: Use,
    pub only: Option<BTreeSet<u64>>,
    pub not: BTreeSet<u64>,
    pub list: Vec<Line>,
}

impl Choice {
    /// The program of the source for this hash and pack stage, if the source has one and the choice considers it at all, with what
    /// becomes of it on a card of `family`. A known bad program is never taken, whatever `--only` says.
    pub fn verdict(&self, hash: u64, stage: u8, family: Family) -> Option<(&Item, Verdict)> {
        let item = self.source.items.get(&(hash, stage))?;
        if self.use_ == Use::Rays && !item.rays() {
            return None;
        }
        let lines = self.list.iter().filter(|l| l.hash == hash && l.stage == stage && !matches!(&l.status, Status::Good(of) if *of != item.content));
        let line = lines.clone().find(|l| l.family.as_deref() == Some(family.name())).or_else(|| lines.clone().find(|l| l.family.is_none()));
        let verdict = match line {
            Some(l) if l.status == Status::Bad => Verdict::KnownBad(l.reason.clone()),
            _ if self.not.contains(&hash) || self.only.as_ref().is_some_and(|only| !only.contains(&hash)) => Verdict::LeftOut,
            Some(_) => Verdict::Take { experimental: false },
            None => Verdict::Take { experimental: true },
        };
        Some((item, verdict))
    }

    /// Of everything that decides which programs are taken: a pack made with another choice is another pack.
    pub fn identity(&self, family: Family) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(b"hustler-prepare-source-v1");
        h.update(self.use_.name().as_bytes());
        h.update(family.name().as_bytes());
        for ((hash, stage), item) in &self.source.items {
            if let Some((_, verdict)) = self.verdict(*hash, *stage, family) {
                h.update(&item.identity);
                h.update(format!("{verdict:?}").as_bytes());
            }
        }
        *h.finalize().as_bytes()
    }
}

/// What a source gave, for the report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub rays_taken: usize,
    pub others_taken: usize,
    pub known_bad_skipped: usize,
    pub experimental_taken: usize,
    /// Considered, but a check failed, so the program made from the player's copy stays.
    pub kept_own: usize,
    pub left_out: usize,
}

impl Counts {
    pub fn add(&mut self, other: &Counts) {
        self.rays_taken += other.rays_taken;
        self.others_taken += other.others_taken;
        self.known_bad_skipped += other.known_bad_skipped;
        self.experimental_taken += other.experimental_taken;
        self.kept_own += other.kept_own;
        self.left_out += other.left_out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAY: u64 = 0x08e5_0a38_1bf0_a55d;
    const PLAIN: u64 = 0x0908_c3a8_5098_c08c;
    const BAD: u64 = 0x191e_caed_66ee_a3b1;
    const GOOD: u64 = 0x1250_dc06_56b3_c091;
    const CONTENT: &str = "0123456789abcdef0123456789abcdef";

    fn item(rays: bool) -> Item {
        Item { code: b"DXBC".to_vec(), files: Files { views: rays.then(|| "0 1 32\n".into()), ..Files::default() }, interface: None, identity: [0; 32], content: CONTENT.into() }
    }

    fn choice(use_: Use, only: Option<&str>, not: &str) -> Choice {
        let items = BTreeMap::from([((RAY, 3), item(true)), ((PLAIN, 3), item(false)), ((BAD, 3), item(true)), ((GOOD, 3), item(true))]);
        let list = parse_list(&format!("{BAD:016x} compute bad any spoils the picture\n{GOOD:016x} compute good:{CONTENT} any seen right\n{GOOD:016x} compute bad nvidia spoils it on nvidia\n")).unwrap();
        Choice {
            source: Source { kind: Kind::Folder, folder: PathBuf::new(), items },
            use_,
            only: only.map(|o| parse_hashes(o).unwrap()),
            not: parse_hashes(not).unwrap(),
            list,
        }
    }

    #[test]
    fn the_shipped_list_reads_and_names_the_programs_that_spoil_the_picture() {
        let list = parse_list(LIST).unwrap();
        let mut named: Vec<_> = list.iter().map(|l| (l.hash, l.stage, l.family.clone())).collect();
        named.sort();
        assert!(named.windows(2).all(|two| two[0] != two[1]), "a program has two lines for the same cards");
        for hash in [0x1d7b_3021_7b39_5cd8, 0x23f7_0fe3_8637_57dc, 0x25eb_c920_75b6_2822, BAD] {
            assert!(list.iter().any(|l| l.hash == hash && l.status == Status::Bad && l.family.is_none()), "{hash:016x}");
        }
    }

    #[test]
    fn a_list_line_without_a_reason_or_with_an_unknown_status_is_refused() {
        assert!(parse_list("191ecaed66eea3b1 compute bad any").is_err());
        assert!(parse_list("191ecaed66eea3b1 compute maybe any why").is_err());
        assert!(parse_list("191ecaed66eea3b1 compute good any why").is_err(), "good says of what content");
        assert!(parse_list("191ecaed66eea3b1 compute good:0123 any why").is_err());
        assert!(parse_list("191ecaed66eea3b1 geometry bad any why").is_err());
        assert!(parse_list("191ecaed66eea3b compute bad any why").is_err());
        assert!(parse_list("191ecaed66eea3b1 compute bad mobile why").is_err());
    }

    #[test]
    fn a_known_bad_program_is_never_taken_not_even_when_only_it_is_asked_for() {
        let c = choice(Use::Everything, Some(&format!("{BAD:016x}")), "");
        assert_eq!(c.verdict(BAD, 3, Family::Amd).unwrap().1, Verdict::KnownBad("spoils the picture".into()));
        assert_eq!(c.verdict(RAY, 3, Family::Amd).unwrap().1, Verdict::LeftOut);
    }

    #[test]
    fn rays_alone_passes_over_programs_without_views() {
        let c = choice(Use::Rays, None, "");
        assert!(c.verdict(PLAIN, 3, Family::Amd).is_none());
        assert_eq!(c.verdict(RAY, 3, Family::Amd).unwrap().1, Verdict::Take { experimental: true });
        let all = choice(Use::Everything, None, "");
        assert_eq!(all.verdict(PLAIN, 3, Family::Amd).unwrap().1, Verdict::Take { experimental: true });
    }

    #[test]
    fn a_program_seen_good_is_taken_without_the_mark_and_a_family_line_wins_over_any() {
        let c = choice(Use::Rays, None, "");
        assert_eq!(c.verdict(GOOD, 3, Family::Amd).unwrap().1, Verdict::Take { experimental: false });
        assert_eq!(c.verdict(GOOD, 3, Family::Nvidia).unwrap().1, Verdict::KnownBad("spoils it on nvidia".into()));
    }

    #[test]
    fn a_program_of_the_same_name_with_another_content_is_experimental() {
        let mut c = choice(Use::Rays, None, "");
        c.source.items.get_mut(&(GOOD, 3)).unwrap().content = "f".repeat(32);
        assert_eq!(c.verdict(GOOD, 3, Family::Amd).unwrap().1, Verdict::Take { experimental: true });
        assert_eq!(c.verdict(GOOD, 3, Family::Nvidia).unwrap().1, Verdict::KnownBad("spoils it on nvidia".into()), "bad is bad with any content");
    }

    #[test]
    fn comments_and_line_ends_of_a_table_are_no_content_and_its_rows_are() {
        let of = |code: &[u8], views: &str| content(code, &[("views", &Some(views.into())), ("cbvs", &None)]);
        let plain = of(b"DXBC", "0 1 32\n");
        assert_eq!(plain, of(b"DXBC", "# k  root parameter  dword\r\n\r\n0  1 32 # the first\r\n"));
        assert_ne!(plain, of(b"DXBC", "0 1 40\n"));
        assert_ne!(plain, of(b"DXBD", "0 1 32\n"));
        assert_ne!(plain, content(b"DXBC", &[("cbvs", &Some("0 1 32\n".into()))]));
    }

    #[test]
    fn only_and_not_leave_out_what_they_name() {
        let only = choice(Use::Rays, Some(&format!("{GOOD:016x}")), "");
        assert_eq!(only.verdict(GOOD, 3, Family::Amd).unwrap().1, Verdict::Take { experimental: false });
        assert_eq!(only.verdict(RAY, 3, Family::Amd).unwrap().1, Verdict::LeftOut);
        let not = choice(Use::Rays, None, &format!("{RAY:016x}, {GOOD:016x}"));
        assert_eq!(not.verdict(RAY, 3, Family::Amd).unwrap().1, Verdict::LeftOut);
        assert_eq!(not.verdict(GOOD, 3, Family::Amd).unwrap().1, Verdict::LeftOut);
        // A program the source does not have is no candidate at all.
        assert!(not.verdict(0x1234, 3, Family::Amd).is_none());
    }

    #[test]
    fn hashes_on_the_command_line_are_sixteen_hex_digits() {
        assert_eq!(parse_hashes("191ecaed66eea3b1,08e50a381bf0a55d").unwrap().len(), 2);
        assert!(parse_hashes("191ecaed66eea3b").is_err());
        assert!(parse_hashes("191ecaed66eea3bz").is_err());
        assert!(parse_hashes("").unwrap().is_empty());
    }

    #[test]
    fn another_choice_is_another_identity() {
        let rays = choice(Use::Rays, None, "");
        assert_ne!(rays.identity(Family::Amd), choice(Use::Everything, None, "").identity(Family::Amd));
        assert_ne!(rays.identity(Family::Amd), choice(Use::Rays, None, &format!("{RAY:016x}")).identity(Family::Amd));
        assert_eq!(rays.identity(Family::Amd), choice(Use::Rays, None, "").identity(Family::Amd));
    }

    /// The reserve folder (`build.rs`) reads as any source does, and the list's rule holds on it. Prints what each choice would take.
    #[cfg(reserve_folder)]
    #[test]
    fn the_reserve_folder_reads_as_a_source() {
        let root = Path::new(env!("OUT_DIR")).join("reserve");
        let source = Source::read(&root).unwrap();
        assert_eq!(source.kind, Kind::Folder);
        let refused = std::fs::read_to_string(root.join("refused.txt")).unwrap();
        let refused = refused.lines().filter(|l| !l.is_empty()).count();
        let written = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace")).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".hlsl")).count();
        assert_eq!(source.items.len() + refused, written);
        let list = parse_list(LIST).unwrap();
        for use_ in [Use::Rays, Use::Everything] {
            let choice = Choice { source: source.clone(), use_, only: None, not: BTreeSet::new(), list: list.clone() };
            let verdicts: Vec<Verdict> = source.items.keys().filter_map(|&(h, s)| choice.verdict(h, s, Family::Amd)).map(|(_, v)| v).collect();
            let bad = verdicts.iter().filter(|v| matches!(v, Verdict::KnownBad(_))).count();
            let experimental = verdicts.iter().filter(|v| **v == Verdict::Take { experimental: true }).count();
            println!("RESERVE {}: {} programs, {} considered, {bad} known bad, {experimental} experimental, {refused} refused by dxc", use_.name(), source.items.len(), verdicts.len());
            if use_ == Use::Rays {
                assert!(verdicts.len() == source.items.values().filter(|i| i.rays()).count());
            } else {
                assert_eq!(verdicts.len(), source.items.len());
                // Every bad program of the list the folder has is known bad here.
                let listed = list.iter().filter(|l| l.status == Status::Bad && source.items.contains_key(&(l.hash, l.stage))).count();
                assert_eq!(bad, listed);
                assert!(bad > 0);
            }
        }
    }

    #[cfg(not(reserve_folder))]
    #[test]
    #[ignore = "the reserve folder is compiled only where DXC names a compiler"]
    fn the_reserve_folder_reads_as_a_source() {}

    #[test]
    fn a_folder_is_read_by_its_file_names_and_a_subfolder_is_passed_over() {
        let root = std::env::temp_dir().join(format!("hustler-prepare-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("shader-replace");
        std::fs::create_dir_all(folder.join("nvidia-od")).unwrap();
        std::fs::write(root.join("vodka-continued.exe"), b"MZ").unwrap();
        std::fs::write(folder.join("08e50a381bf0a55d.compute.dxil"), b"one").unwrap();
        std::fs::write(folder.join("08e50a381bf0a55d.compute.views"), "0 1 32\n").unwrap();
        std::fs::write(folder.join("0908c3a85098c08c.compute.dxil"), b"two").unwrap();
        std::fs::write(folder.join("0908c3a85098c08c.compute.interface"), "user 0 group-base\n").unwrap();
        std::fs::write(folder.join("1d7b30217b395cd8.vertex.views"), "0 1 32\n").unwrap();
        std::fs::write(folder.join("nvidia-od/191ecaed66eea3b1.compute.dxil"), b"three").unwrap();
        std::fs::write(folder.join("README.md"), "no program").unwrap();
        let source = Source::read(&root).unwrap();
        assert_eq!(source.kind, Kind::VodkaContinued);
        assert_eq!(source.items.keys().copied().collect::<Vec<_>>(), [(RAY, 3), (PLAIN, 3)]);
        assert!(source.items[&(RAY, 3)].rays() && !source.items[&(PLAIN, 3)].rays());
        assert_eq!(source.items[&(PLAIN, 3)].interface.as_deref(), Some("user 0 group-base\n"));
        let again = Source::read(&folder).unwrap();
        assert_eq!(again.kind, Kind::VodkaContinued);
        assert_eq!(again.items[&(RAY, 3)].identity, source.items[&(RAY, 3)].identity);
        std::fs::write(folder.join("08e50a381bf0a55d.compute.views"), "0 1 40\n").unwrap();
        assert_ne!(Source::read(&root).unwrap().items[&(RAY, 3)].identity, source.items[&(RAY, 3)].identity);
        std::fs::remove_file(root.join("vodka-continued.exe")).unwrap();
        assert_eq!(Source::read(&root).unwrap().kind, Kind::Folder);
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(Source::read(&empty).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
