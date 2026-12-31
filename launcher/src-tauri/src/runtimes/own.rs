//! A library the player chose instead of the maker's original. It is kept beside the settings, so that an update of VIceH leaves it alone,
//! and is never taken from or given to another port. VIceH cannot check such a file, and says so wherever it shows it.
use super::*;

const FOLDER: &str = "own-libraries";
const LIST: &str = "own-libraries.json";

/// SHA-256 of the player's own files, by the name the notes use.
#[derive(Default)]
pub(crate) struct Own(BTreeMap<String, String>);

impl Own {
    pub(crate) fn of(base: &Path) -> Self {
        Self(fs::read(base.join(LIST)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default())
    }

    fn save(&self, base: &Path) -> Result<()> {
        crate::settings::atomic_write(&base.join(LIST), &serde_json::to_vec_pretty(&self.0)?)
    }

    pub(super) fn sum(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
}

fn kept(base: &Path, key: &str) -> PathBuf {
    base.join(FOLDER).join(key)
}

/// A 64-bit Windows library, by its headers. Nothing of it is run.
fn is_library(file: &Path) -> Result<bool> {
    let mut file = File::open(file)?;
    let mut head = [0; 0x40];
    file.read_exact(&mut head)?;
    if &head[..2] != b"MZ" {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(u64::from(u32::from_le_bytes(head[0x3C..].try_into()?))))?;
    let mut pe = [0; 6];
    file.read_exact(&mut pe)?;
    Ok(&pe[..4] == b"PE\0\0" && u16::from_le_bytes([pe[4], pe[5]]) == 0x8664)
}

fn place(source: &Path, target: &Path) -> Result<()> {
    let dir = target.parent().context("Missing runtime directory")?;
    fs::create_dir_all(dir)?;
    let mut copy = NamedTempFile::new_in(dir)?;
    std::io::copy(&mut File::open(source)?, &mut copy)?;
    copy.as_file().sync_all()?;
    copy.persist(target).with_context(|| format!("Installing {}", target.display()))?;
    Ok(())
}

/// Uses `file` in the place of the library with that name.
pub(crate) fn choose(base: &Path, root: &Path, id: &str, name: &str, file: &Path) -> Result<()> {
    let package = lookup(id)?;
    let member = package.members.iter().find(|member| member.name == name && !member.is_text()).context("Unknown runtime package")?;
    ensure!(file.metadata()?.len() <= member.size_limit(), "File exceeds the download limit");
    ensure!(is_library(file).unwrap_or(false), "This is not a 64-bit Windows library (DLL)");
    let sum = hash(File::open(file)?, member.size_limit())?;
    let key = notes::key(package, member);
    let _transaction = crate::updater::begin_file_transaction()?;
    let mut own = Own::of(base);
    if sum.eq_ignore_ascii_case(member.sha256) {
        // The original after all.
        own.0.remove(&key);
        place(file, &root.join(&key))?;
        let mut notes = Notes::of(root);
        notes.placed(&key, member.sha256, notes::Origin::Hand);
        notes.save();
        return own.save(base);
    }
    let kept = kept(base, &key);
    place(file, &kept)?;
    // What was copied counts, should the file have changed meanwhile.
    own.0.insert(key.clone(), hash(File::open(&kept)?, member.size_limit())?);
    own.save(base)?;
    place(&kept, &root.join(&key))
}

/// Takes the player's own files of a package away again. The originals are then missing and are fetched as always.
pub(crate) fn forget(base: &Path, root: &Path, id: &str) -> Result<()> {
    let package = lookup(id)?;
    let _transaction = crate::updater::begin_file_transaction()?;
    let mut own = Own::of(base);
    for member in package.members {
        let key = notes::key(package, member);
        let Some(sum) = own.0.get(&key).cloned() else { continue };
        let there = root.join(&key);
        if File::open(&there).ok().and_then(|file| hash(file, member.size_limit()).ok()).is_some_and(|now| now == sum) {
            fs::remove_file(&there).with_context(|| format!("Removing {}", there.display()))?;
        }
        own.0.remove(&key);
        own.save(base)?;
        let _ = fs::remove_file(kept(base, &key));
    }
    Ok(())
}

/// Puts the player's own files where this version of VIceH looks for them.
pub(crate) fn bring(base: &Path, root: &Path) -> Result<()> {
    let own = Own::of(base);
    for package in PACKAGES {
        for member in package.members {
            let key = notes::key(package, member);
            let Some(sum) = own.0.get(&key) else { continue };
            let (from, to) = (kept(base, &key), root.join(&key));
            let mut notes = Notes::of(root);
            if from.is_file() && notes.sum(&key, &to, member.size_limit(), false).as_ref() != Some(sum) {
                place(&from, &to)?;
            }
        }
    }
    Ok(())
}
