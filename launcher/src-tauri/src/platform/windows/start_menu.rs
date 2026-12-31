use std::{
    fs::File,
    io::Read,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use super::shortcut::{delete_open, open_to_delete, string, with_link};
use crate::start_menu::{Link, MARK};
use ::windows::{
    Win32::{
        System::Com::{CoTaskMemFree, IPersistStream},
        UI::Shell::{FOLDERID_Programs, KF_FLAG_DEFAULT, SHCreateMemStream, SHGetKnownFolderPath},
    },
    core::{HSTRING, Interface},
};
use anyhow::{Context, Result, ensure};

/// The current user's own Programs folder, also when it was moved. No
/// administrator is needed to write there.
pub(crate) fn folder() -> Result<Option<PathBuf>> {
    // SAFETY: the returned string is copied before it is freed, once.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)
            .context("Could not locate the Start menu folder")?;
        let folder = std::ffi::OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(Some(folder.into()))
    }
}

/// None when the data is not a shell link. The target is neither resolved nor run.
pub(crate) fn read(data: &[u8]) -> Result<Option<Link>> {
    if data.is_empty() {
        return Ok(None);
    }
    with_link(|link, _| {
        let mut target = [0; 32768];
        let mut arguments = [0; 1024];
        let mut comment = [0; 1024];
        // SAFETY: the buffers live through each call.
        unsafe {
            let stream = SHCreateMemStream(Some(data)).context("Reading the shortcut")?;
            if link.cast::<IPersistStream>()?.Load(&stream).is_err() {
                return Ok(None);
            }
            link.GetPath(&mut target, std::ptr::null_mut(), 0)?;
            link.GetArguments(&mut arguments)?;
            link.GetDescription(&mut comment)?;
        }
        Ok(Some(Link {
            target: string(&target).into(),
            arguments: string(&arguments).to_string_lossy().into_owned(),
            comment: string(&comment).to_string_lossy().into_owned(),
        }))
    })
}

/// A new shortcut, or the one in `existing` with its program replaced.
pub(crate) fn write(path: &Path, exe: &Path, existing: Option<&[u8]>) -> Result<()> {
    let dir = HSTRING::from(exe.parent().context("Could not locate the launcher folder")?);
    let target = HSTRING::from(exe);
    with_link(|link, file| {
        // SAFETY: all inputs are owned, NUL-terminated UTF-16 strings.
        unsafe {
            if let Some(data) = existing {
                let stream = SHCreateMemStream(Some(data)).context("Reading the shortcut")?;
                link.cast::<IPersistStream>()?.Load(&stream)?;
            }
            link.SetPath(&target)?;
            link.SetWorkingDirectory(&dir)?;
            link.SetIconLocation(&target, 0)?;
            link.SetDescription(&HSTRING::from(MARK))?;
            file.Save(&HSTRING::from(path), true)?;
        }
        Ok(())
    })
}

/// Deletes the file only while it still holds `data`.
pub(crate) fn remove(path: &Path, data: &[u8]) -> Result<()> {
    let file: File = open_to_delete(path)?;
    let mut now = Vec::new();
    (&file).take(data.len() as u64 + 1).read_to_end(&mut now)?;
    ensure!(now == data, "The Start menu shortcut changed. The file was kept.");
    delete_open(&file)
}

#[test]
fn a_correction_keeps_the_hotkey_of_the_player() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("old.exe"), dir.path().join("new.exe"));
    for exe in [&old, &new] {
        std::fs::write(exe, b"fixture").unwrap();
    }
    let path = dir.path().join("a.lnk");
    write(&path, &old, None).unwrap();
    let load = |link: &::windows::Win32::UI::Shell::IShellLinkW| {
        let data = std::fs::read(&path).unwrap();
        // SAFETY: the stream lives through the call.
        unsafe { link.cast::<IPersistStream>().unwrap().Load(&SHCreateMemStream(Some(&data)).unwrap()).unwrap() }
    };
    with_link(|link, file| {
        load(link);
        // SAFETY: only the test's own file is loaded and saved.
        unsafe {
            link.SetHotkey(0x0641)?;
            file.Save(&HSTRING::from(path.as_path()), true)?;
        }
        Ok(())
    })
    .unwrap();
    write(&path, &new, Some(&std::fs::read(&path).unwrap())).unwrap();
    let link = read(&std::fs::read(&path).unwrap()).unwrap().unwrap();
    assert_eq!(link.target, new);
    assert_eq!(link.comment, MARK);
    with_link(|link, _| {
        load(link);
        // SAFETY: reads the loaded link only.
        assert_eq!(unsafe { link.GetHotkey()? }, 0x0641);
        Ok(())
    })
    .unwrap();
}

#[test]
fn the_programs_folder_belongs_to_the_user() {
    let folder = folder().unwrap().unwrap();
    assert!(folder.is_dir(), "{}", folder.display());
}
