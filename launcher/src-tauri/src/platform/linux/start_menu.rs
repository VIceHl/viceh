//! No Start menu here. The tests of the shared rules use a plain text link.
use crate::start_menu::Link;
use anyhow::Result;
use std::path::{Path, PathBuf};

pub(crate) fn folder() -> Result<Option<PathBuf>> {
    Ok(None)
}

#[cfg(test)]
pub(crate) fn read(data: &[u8]) -> Result<Option<Link>> {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.lines();
    Ok((|| {
        Some(Link {
            target: lines.next()?.into(),
            arguments: lines.next()?.into(),
            comment: lines.next()?.into(),
        })
    })())
}
#[cfg(test)]
pub(crate) fn write(path: &Path, exe: &Path, _: Option<&[u8]>) -> Result<()> {
    Ok(std::fs::write(path, format!("{}\n\n{}", exe.display(), crate::start_menu::MARK))?)
}
#[cfg(test)]
pub(crate) fn remove(path: &Path, data: &[u8]) -> Result<()> {
    anyhow::ensure!(std::fs::read(path)? == data, "The Start menu shortcut changed.");
    Ok(std::fs::remove_file(path)?)
}

#[cfg(not(test))]
pub(crate) fn read(_: &[u8]) -> Result<Option<Link>> {
    Ok(None)
}
#[cfg(not(test))]
pub(crate) fn write(_: &Path, _: &Path, _: Option<&[u8]>) -> Result<()> {
    anyhow::bail!("The Start menu is available on Windows only")
}
#[cfg(not(test))]
pub(crate) fn remove(_: &Path, _: &[u8]) -> Result<()> {
    anyhow::bail!("The Start menu is available on Windows only")
}
