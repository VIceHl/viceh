//! What was found out about each library file, so that a start does not have to read some 200 MB again: size, date and
//! SHA-256. Only a file whose size or date is another one than noted is read anew. The notes lie beside the libraries.
use super::*;
use serde::Deserialize;

const FILE: &str = ".libraries.json";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    size: u64,
    modified: u64,
    sha256: String,
    /// The SHA-256 VIceH itself put there. Where a later release wants another file, this tells an update from a file of the player's.
    placed: String,
    from: String,
}

/// Where a file came from.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    Maker,
    Computer,
    Hand,
}

impl Origin {
    fn name(self) -> &'static str {
        match self {
            Origin::Maker => "maker",
            Origin::Computer => "computer",
            Origin::Hand => "hand",
        }
    }
}

pub(super) struct Notes {
    path: PathBuf,
    files: BTreeMap<String, Note>,
    changed: bool,
}

/// How a file is named in the notes.
pub(super) fn key(package: &Package, member: &Member) -> String {
    if package.folder.is_empty() { member.name.into() } else { format!("{}/{}", package.folder, member.name) }
}

fn stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = path.metadata().ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((meta.len(), u64::try_from(modified.as_nanos()).ok()?))
}

impl Notes {
    pub(super) fn of(root: &Path) -> Self {
        let path = root.join(FILE);
        let files = fs::read(&path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        Self { path, files, changed: false }
    }

    /// The SHA-256 of a file. `full`: read it even if nothing about it changed.
    pub(super) fn sum(&mut self, key: &str, path: &Path, limit: u64, full: bool) -> Option<String> {
        let (size, modified) = stamp(path)?;
        if !full && let Some(note) = self.files.get(key) && (note.size, note.modified) == (size, modified) && !note.sha256.is_empty() {
            return Some(note.sha256.clone());
        }
        let sha256 = hash(File::open(path).ok()?, limit).ok()?;
        let note = self.files.entry(key.into()).or_default();
        let next = Note { size, modified, sha256: sha256.clone(), ..note.clone() };
        if *note != next {
            *note = next;
            self.changed = true;
        }
        Some(sha256)
    }

    pub(super) fn placed(&mut self, key: &str, sha256: &str, from: Origin) {
        let note = self.files.entry(key.into()).or_default();
        note.placed = sha256.to_ascii_lowercase();
        note.from = from.name().into();
        self.changed = true;
    }

    /// Whether VIceH put this very content there.
    pub(super) fn put(&self, key: &str, sha256: &str) -> bool {
        self.files.get(key).is_some_and(|note| note.placed.eq_ignore_ascii_case(sha256))
    }

    pub(super) fn from(&self, key: &str) -> Option<&str> {
        self.files.get(key).map(|note| note.from.as_str()).filter(|from| !from.is_empty())
    }

    /// Without them the next start only takes longer.
    pub(super) fn save(&self) {
        if self.changed && let Ok(text) = serde_json::to_vec_pretty(&self.files) {
            let _ = crate::settings::atomic_write(&self.path, &text);
        }
    }
}
