//! The launcher's own entry in the Start menu of the current user, so that
//! Windows search finds a launcher that was only unpacked. The file on disk is
//! the only state. Creating, taking over and removing it needs a click. The one
//! change made without a click is a target that no longer exists.
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use tauri::{AppHandle, async_runtime};

use crate::{Reply, platform::start_menu as platform, reply, shortcut::launcher_path};

const NAME: &str = "VIceH.lnk";
/// Written into the shortcut's comment. It tells ours from any other `VIceH.lnk`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) const MARK: &str = "VIceH launcher";
const LIMIT: u64 = 1024 * 1024;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// What a shell link says, without resolving it.
pub(crate) struct Link {
    pub target: PathBuf,
    pub arguments: String,
    pub comment: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub(crate) enum Entry {
    Off,
    /// Ours, and it starts this copy.
    On,
    /// Ours, and it starts another copy that is still there.
    Elsewhere { target: PathBuf },
    /// Not ours. It is never changed or removed.
    Foreign,
}

/// Nothing where the system has no such menu.
#[tauri::command]
pub(crate) async fn start_menu_shortcut(app: AppHandle) -> Reply<Option<Entry>> {
    run(app, refresh).await
}

#[tauri::command]
pub(crate) async fn set_start_menu_shortcut(app: AppHandle, on: bool) -> Reply<Option<Entry>> {
    run(app, move |folder, exe| turn(folder, exe, on)).await
}

async fn run(
    app: AppHandle,
    action: impl FnOnce(&Path, &Path) -> Result<Entry> + Send + 'static,
) -> Reply<Option<Entry>> {
    async_runtime::spawn_blocking(move || {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|held| held.into_inner());
        reply((|| {
            let Some(folder) = platform::folder()? else {
                return Ok(None);
            };
            let exe = launcher_path(&app).context("Could not locate the launcher")?;
            action(&folder, &exe).map(Some)
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The state, after a shortcut whose program was moved or deleted is corrected.
fn refresh(folder: &Path, exe: &Path) -> Result<Entry> {
    let path = folder.join(NAME);
    let (entry, data) = look(&path, exe)?;
    if let Entry::Elsewhere { target } = &entry {
        // A drive that does not answer may still hold the other copy.
        if !target.try_exists().unwrap_or(true) {
            rewrite(&path, exe, &data)?;
            return Ok(look(&path, exe)?.0);
        }
    }
    Ok(entry)
}

fn turn(folder: &Path, exe: &Path, on: bool) -> Result<Entry> {
    ensure!(exe.is_absolute() && exe.is_file(), "Could not locate the launcher.");
    let path = folder.join(NAME);
    let (entry, data) = look(&path, exe)?;
    match entry {
        Entry::Off if on => {
            let temp = staged(folder)?;
            platform::write(&temp, exe, None).context("Writing the Start menu shortcut")?;
            temp.persist_noclobber(&path).context("Saving the Start menu shortcut")?;
        }
        Entry::Elsewhere { .. } if on => rewrite(&path, exe, &data)?,
        Entry::On if !on => platform::remove(&path, &data).context("Removing the Start menu shortcut")?,
        // Already as asked, another copy's, or not ours.
        _ => {}
    }
    Ok(look(&path, exe)?.0)
}

/// Points our shortcut at this copy and keeps what else the player set on it.
fn rewrite(path: &Path, exe: &Path, data: &[u8]) -> Result<()> {
    let temp = staged(path.parent().context("Missing Start menu folder")?)?;
    platform::write(&temp, exe, Some(data)).context("Writing the Start menu shortcut")?;
    ensure!(
        fs::read(path).context("Reading the Start menu shortcut")? == data,
        "The Start menu shortcut changed. The file was kept."
    );
    temp.persist(path).context("Saving the Start menu shortcut")
}

// Not a .lnk, so that the search never lists it.
fn staged(folder: &Path) -> Result<tempfile::TempPath> {
    Ok(tempfile::Builder::new()
        .prefix(".viceh-")
        .suffix(".tmp")
        .tempfile_in(folder)
        .context("Creating a temporary Start menu shortcut")?
        .into_temp_path())
}

fn look(path: &Path, exe: &Path) -> Result<(Entry, Vec<u8>)> {
    let foreign = || Ok((Entry::Foreign, Vec::new()));
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((Entry::Off, Vec::new())),
        Err(error) => return Err(error).context("Checking the Start menu shortcut"),
        Ok(meta) if !meta.is_file() || meta.len() > LIMIT => return foreign(),
        Ok(_) => {}
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(LIMIT).read_to_end(&mut data))
        .context("Reading the Start menu shortcut")?;
    let Some(link) = platform::read(&data)? else {
        return foreign();
    };
    if link.comment != MARK || !link.arguments.is_empty() {
        return foreign();
    }
    let here = link.target == exe || same_file::is_same_file(&link.target, exe).unwrap_or(false);
    let entry = if here { Entry::On } else { Entry::Elsewhere { target: link.target } };
    Ok((entry, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Menu {
        root: tempfile::TempDir,
    }

    impl Menu {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join("Programs")).unwrap();
            Self { root }
        }
        fn folder(&self) -> PathBuf {
            self.root.path().join("Programs")
        }
        fn link(&self) -> PathBuf {
            self.folder().join(NAME)
        }
        fn copy(&self, name: &str) -> PathBuf {
            let dir = self.root.path().join(name);
            fs::create_dir(&dir).unwrap();
            let exe = dir.join("vodka-launcher.exe");
            fs::write(&exe, name).unwrap();
            exe
        }
        /// Only the shortcut may stay behind, never a temporary file.
        fn files(&self) -> usize {
            fs::read_dir(self.folder()).unwrap().count()
        }
    }

    fn target(menu: &Menu) -> PathBuf {
        platform::read(&fs::read(menu.link()).unwrap()).unwrap().unwrap().target
    }

    #[test]
    fn nothing_is_written_before_it_is_asked_for_and_off_removes_it() {
        let menu = Menu::new();
        let exe = menu.copy("VIceH ção 日本語");
        assert_eq!(refresh(&menu.folder(), &exe).unwrap(), Entry::Off);
        assert_eq!(turn(&menu.folder(), &exe, false).unwrap(), Entry::Off);
        assert_eq!(menu.files(), 0);
        assert_eq!(turn(&menu.folder(), &exe, true).unwrap(), Entry::On);
        assert_eq!(target(&menu), exe);
        let written = fs::read(menu.link()).unwrap();
        assert_eq!(turn(&menu.folder(), &exe, true).unwrap(), Entry::On);
        assert_eq!(refresh(&menu.folder(), &exe).unwrap(), Entry::On);
        assert_eq!(fs::read(menu.link()).unwrap(), written);
        assert_eq!(menu.files(), 1);
        assert_eq!(turn(&menu.folder(), &exe, false).unwrap(), Entry::Off);
        assert_eq!(menu.files(), 0);
    }

    #[test]
    fn a_shortcut_deleted_by_hand_reads_as_off_and_stays_deleted() {
        let menu = Menu::new();
        let exe = menu.copy("a");
        turn(&menu.folder(), &exe, true).unwrap();
        fs::remove_file(menu.link()).unwrap();
        assert_eq!(refresh(&menu.folder(), &exe).unwrap(), Entry::Off);
        assert_eq!(menu.files(), 0);
    }

    #[test]
    fn a_moved_launcher_corrects_its_shortcut() {
        let menu = Menu::new();
        let old = menu.copy("old place");
        turn(&menu.folder(), &old, true).unwrap();
        let moved = menu.root.path().join("new place é");
        fs::rename(old.parent().unwrap(), &moved).unwrap();
        let exe = moved.join("vodka-launcher.exe");
        assert_eq!(refresh(&menu.folder(), &exe).unwrap(), Entry::On);
        assert_eq!(target(&menu), exe);
        assert_eq!(menu.files(), 1);
    }

    #[test]
    fn another_copy_keeps_its_shortcut_until_it_is_taken_over() {
        let menu = Menu::new();
        let (first, second) = (menu.copy("first"), menu.copy("second"));
        turn(&menu.folder(), &first, true).unwrap();
        let written = fs::read(menu.link()).unwrap();
        let elsewhere = || Entry::Elsewhere { target: first.clone() };
        assert_eq!(refresh(&menu.folder(), &second).unwrap(), elsewhere());
        assert_eq!(turn(&menu.folder(), &second, false).unwrap(), elsewhere());
        assert_eq!(fs::read(menu.link()).unwrap(), written);
        assert_eq!(turn(&menu.folder(), &second, true).unwrap(), Entry::On);
        assert_eq!(target(&menu), second);
        assert_eq!(refresh(&menu.folder(), &first).unwrap(), Entry::Elsewhere { target: second });
        assert_eq!(menu.files(), 1);
    }

    #[test]
    fn a_file_that_is_not_ours_is_never_touched() {
        let menu = Menu::new();
        let exe = menu.copy("a");
        fs::write(menu.link(), b"somebody else's").unwrap();
        for on in [true, false] {
            assert_eq!(turn(&menu.folder(), &exe, on).unwrap(), Entry::Foreign);
        }
        assert_eq!(refresh(&menu.folder(), &exe).unwrap(), Entry::Foreign);
        assert_eq!(fs::read(menu.link()).unwrap(), b"somebody else's");
        fs::remove_file(menu.link()).unwrap();
        fs::create_dir(menu.link()).unwrap();
        assert_eq!(turn(&menu.folder(), &exe, true).unwrap(), Entry::Foreign);
        assert_eq!(menu.files(), 1);
    }

    #[test]
    fn a_missing_folder_or_a_changed_file_is_an_error_and_changes_nothing() {
        let menu = Menu::new();
        let (first, second) = (menu.copy("first"), menu.copy("second"));
        assert!(turn(&menu.root.path().join("missing"), &first, true).is_err());
        turn(&menu.folder(), &first, true).unwrap();
        let written = fs::read(menu.link()).unwrap();
        fs::write(menu.link(), b"replaced").unwrap();
        assert!(rewrite(&menu.link(), &second, &written).is_err());
        assert!(platform::remove(&menu.link(), &written).is_err());
        assert_eq!(fs::read(menu.link()).unwrap(), b"replaced");
        assert_eq!(menu.files(), 1);
    }

    #[test]
    fn the_page_reads_the_state_by_name() {
        let json = |entry| serde_json::to_value(entry).unwrap();
        assert_eq!(json(Entry::On), serde_json::json!({ "state": "on" }));
        assert_eq!(
            json(Entry::Elsewhere { target: "x".into() }),
            serde_json::json!({ "state": "elsewhere", "target": "x" })
        );
    }
}
