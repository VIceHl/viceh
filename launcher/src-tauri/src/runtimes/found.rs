//! Libraries that lie on this computer already, because another port of the game brought them. Only folders are looked into that belong to
//! such a port, that the settings name, or that are VIceH's own: never a whole disk. Nothing of theirs is run or loaded, and what was
//! found stays out of logs and reports. A file is copied, not linked: another program may change or remove its own at any time.
use super::*;
use crate::{config::Config, process::pack};

/// So many folders inside a known one are looked into.
const MOST_INSIDE: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) dir: PathBuf,
    /// VIceH's own, from another version or from a preparation.
    pub(crate) own: bool,
}

/// What lies where, for the page.
#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct Found {
    pub(crate) id: &'static str,
    folder: PathBuf,
    own: bool,
}

fn inside(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten().take(MOST_INSIDE * 8);
    entries.map(|entry| entry.path()).filter(|path| path.is_dir()).take(MOST_INSIDE).collect()
}

pub(crate) fn places(config: &Config, base: &Path) -> Vec<Place> {
    let mut found = Vec::new();
    let mut add = |dir: PathBuf, own: bool| {
        if dir.is_absolute() && crate::platform::fixed_drive(&dir) && dir.is_dir() && !found.iter().any(|place: &Place| place.dir == dir) {
            found.push(Place { dir, own });
        }
    };
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_owned())) {
        add(dir, true);
    }
    add(config.new_program_dir(), true);
    for (home, own) in crate::renderers::version_folders(base) {
        for dir in inside(&home) {
            add(dir, own);
        }
    }
    let paths = &config.paths;
    for named in [paths.larp_exe.parent().map(Path::to_owned), Some(paths.game_dir.clone()), Some(config.launch.shader_folder.clone())] {
        if let Some(dir) = named {
            add(dir, false);
        }
    }
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let known = ["Vodka Continued", "HustlerAMD", "Hustler", "larp"];
    for home in pack::vodka_continued().into_iter().chain(local.iter().flat_map(|local| known.map(|name| local.join(name)))) {
        add(home.clone(), false);
        for dir in inside(&home) {
            add(dir, false);
        }
    }
    found
}

/// Where a port keeps a package below its own folder.
fn spots<'a>(place: &'a Path, package: &'a Package) -> impl Iterator<Item = PathBuf> + 'a {
    [place.join(package.folder), place.join("bin").join(package.folder), place.to_owned(), place.join("bin")].into_iter()
}

/// All of `members` with exactly the noted content, each in one of the places. By size first, so that little is read in vain.
pub(super) fn find<'a>(package: &'a Package, members: &[&'a Member], places: &[Place], root: &Path) -> Option<Vec<(&'a Member, PathBuf, bool)>> {
    let target = root.join(package.folder);
    let mut all = Vec::new();
    for member in members {
        let here = places.iter().flat_map(|place| spots(&place.dir, package).map(move |dir| (dir, place.own))).find_map(|(dir, own)| {
            let file = dir.join(member.name);
            let fits = member.size > 0 && dir != target && file.metadata().is_ok_and(|meta| meta.is_file() && meta.len() == member.size);
            let same = || File::open(&file).ok().and_then(|open| hash(open, member.size_limit()).ok()).is_some_and(|sum| sum.eq_ignore_ascii_case(member.sha256));
            (fits && same()).then_some((file, own))
        });
        match here {
            Some((file, own)) => all.push((*member, file, own)),
            // (A licence text is one click away on the page.)
            None if member.is_text() => {}
            None => return None,
        }
    }
    (!all.is_empty()).then_some(all)
}

/// Copies them beside the target and looks at each copy, not at the original, which may change meanwhile.
pub(super) fn copy<'a>(found: &[(&'a Member, PathBuf, bool)], dir: &Path) -> Result<Staged<'a>> {
    found.iter().map(|(member, file, _)| Ok((*member, stage(File::open(file)?, dir, member)?))).collect()
}

/// For each package that is not there: whether this computer has it.
pub(crate) fn list(root: &Path, places: &[Place]) -> Vec<Found> {
    let mut notes = Notes::of(root);
    bulk_packages()
        .filter_map(|package| {
            let current = look(root, package, &mut notes, &own::Own::default(), false);
            let members: Vec<_> = package.members.iter().filter(|member| current.missing.contains(&member.name) && !member.is_text()).collect();
            let found = find(package, &members, places, root)?;
            let (_, file, own) = found.first()?;
            Some(Found { id: package.id, folder: file.parent()?.to_owned(), own: *own })
        })
        .collect()
}
