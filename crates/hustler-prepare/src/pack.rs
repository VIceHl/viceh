//! Translates the player's shader containers into the renderer's pack format.
use larp_shader::emit::{self, HostShader};
use larp_shader::{HwStage, RootType};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use crate::sidecar;
use crate::source::{Choice, Counts, Family, Item, Verdict};

use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIFactory1};

#[derive(Clone, Debug)]
pub struct PackPaths {
    pub containers: PathBuf,
    /// The programs to translate, as [`write_programs`] writes them.
    pub programs: PathBuf,
    pub views: PathBuf,
    pub compiled: PathBuf,
    pub output: PathBuf,
    /// Folder of the finished programs, kept across runs and shared by shard processes.
    pub work: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackFailure {
    pub reason: String,
    pub entries: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackReport {
    pub programs: usize,
    pub bytes: usize,
    pub joined_keys: Vec<String>,
    /// What is wrong, and as `(note)` what is merely worth knowing. An entry that is about a program begins with its hash.
    pub failures: Vec<PackFailure>,
    /// What another source of programs gave, when there is one.
    pub counts: Counts,
}

/// Whether the card's driver compiles a finished program, given its binding data and code. A program of another source is taken only
/// when it does.
pub type CardCheck<'a> = &'a (dyn Fn(&[u8], &[u8]) -> Result<(), String> + Sync);

fn u32_at(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }
pub(crate) fn hash(b: &[u8]) -> u64 { u64::from_be_bytes(blake3::hash(b).as_bytes()[..8].try_into().unwrap()) }

/// The binding data as `bindings.rs` reads it: VODKA's cache body with no code in it.
fn face(s: &HostShader, rows: &[[u32; 4]]) -> Vec<u8> {
    let mut o = b"VSH5".to_vec();
    let w = |o: &mut Vec<u8>, v: u32| o.extend(v.to_le_bytes());
    w(&mut o, match s.stage { HwStage::Vs => 4, HwStage::Ps => 5, HwStage::Ms => 6, HwStage::Cs => 7, _ => 0 });
    w(&mut o, 0);
    w(&mut o, s.user_data.len() as u32);
    for u in &s.user_data {
        let root = match u.root { RootType::Constants => 0, RootType::Descriptor => 1, RootType::Table => 2, RootType::ImmediateSampler => 3, RootType::ResourceHeap => 4, RootType::SamplerHeap => 5, RootType::Other(x) => 6 + x };
        for v in [u.index, u.slot.into(), root, u.dword] { w(&mut o, v) }
    }
    w(&mut o, s.samplers.len() as u32);
    s.samplers.iter().flatten().for_each(|&v| w(&mut o, v));
    w(&mut o, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [a, b, c] = t.address;
        for v in [t.filter, a, b, c, t.mip_lod_bias.to_bits(), t.max_anisotropy, t.comparison, t.border, t.min_lod.to_bits(), t.max_lod.to_bits()] { w(&mut o, v) }
    }
    for l in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] { w(&mut o, l.len() as u32); o.extend(l) }
    w(&mut o, s.root_indexed_views.len() as u32);
    for v in &s.root_indexed_views { for x in [v.table_slot.into(), v.constant_slot.into(), v.constant_dword, v.byte_offset, v.shift.into()] { w(&mut o, x) } }
    w(&mut o, s.half_views.len() as u32);
    for &(a, b) in &s.half_views { w(&mut o, a.into()); w(&mut o, b) }
    w(&mut o, s.half_accesses);
    s.lds_meetings.iter().for_each(|&n| w(&mut o, n));
    w(&mut o, s.constant_reads.len() as u32);
    for &(a, b, c, d) in &s.constant_reads { for v in [a.into(), b, c, d] { w(&mut o, v) } }
    w(&mut o, s.slot_views.len() as u32);
    for &(a, b) in &s.slot_views { w(&mut o, a.into()); w(&mut o, b) }
    w(&mut o, s.promoted_cbvs.len() as u32);
    for &(a, b, c) in &s.promoted_cbvs { for v in [a.into(), b.into(), c] { w(&mut o, v) } }
    w(&mut o, (s.promoted_srvs.len() + rows.len()) as u32);
    for &(a, b, c, d) in &s.promoted_srvs { for v in [a.into(), b.into(), c, d] { w(&mut o, v) } }
    rows.iter().flatten().for_each(|&v| w(&mut o, v));
    w(&mut o, s.promoted_table_srvs.len() as u32);
    for &(a, b, c, d) in &s.promoted_table_srvs { for v in [a.into(), b.into(), c, d.into()] { w(&mut o, v) } }
    w(&mut o, s.promoted_bundle.into());
    w(&mut o, s.promoted_samplers.len() as u32);
    for &(a, b, c, d) in &s.promoted_samplers { for v in [a.into(), b.into(), c, d.into()] { w(&mut o, v) } }
    w(&mut o, s.promoted_table_uavs.len() as u32);
    for &(a, b, c, d) in &s.promoted_table_uavs { for v in [a.into(), b.into(), c, d.into()] { w(&mut o, v) } }
    w(&mut o, u32::from(s.packed_shifts));
    w(&mut o, s.raw_uav_shift_base.into());
    o.extend([0; 32]);
    o
}

/// The structure rows of a translated program, from its own user words: the word of kind `USER_RTAS + k` names the root parameter and
/// dword the structure at `t248 + k` was loaded from; it has places when the translator also declares `u248 + k`.
fn rows_of(words: impl Iterator<Item = (u32, u8, u32)>, uavs: &[u8]) -> Vec<[u32; 4]> {
    words.filter(|&(code, ..)| (0x105..=0x108).contains(&code)).map(|(code, slot, dword)| {
        let register = 248 + code - 0x105;
        [register, slot.into(), dword / 8, u32::from(uavs.contains(&(register as u8)))]
    }).collect()
}

/// A translated program's rows and, if its declared registers and entries do not agree both ways, the reason.
fn checked(h: &HostShader) -> (Vec<[u32; 4]>, Option<String>) {
    let rows = rows_of(h.user_data.iter().filter_map(|u| match u.root { RootType::Other(k) => Some((k, u.slot, u.dword)), _ => None }), &h.root_uavs);
    let t: Vec<u8> = h.promoted_srvs.iter().map(|p| p.0).chain(rows.iter().map(|r| r[0] as u8)).collect();
    let b: Vec<u8> = h.promoted_cbvs.iter().map(|p| p.0).collect();
    let why = gap(&h.root_cbvs, &h.root_srvs, &h.root_uavs, &b, &t, &uav_entries(&rows));
    (rows, why)
}

/// [`checked`] for the second translator's program.
fn checked_rays(h: &larp_shader_rays::emit::HostShader) -> (Vec<[u32; 4]>, Option<String>) {
    let rows = rows_of(h.user_data.iter().filter_map(|u| match u.root { larp_shader_rays::native::RootType::Other(k) => Some((k, u.slot, u.dword)), _ => None }), &h.root_uavs);
    let t: Vec<u8> = h.promoted_srvs.iter().map(|p| p.0).chain(rows.iter().map(|r| r[0] as u8)).collect();
    let b: Vec<u8> = h.promoted_cbvs.iter().map(|p| p.0).collect();
    let why = gap(&h.root_cbvs, &h.root_srvs, &h.root_uavs, &b, &t, &uav_entries(&rows));
    (rows, why)
}

/// The entries of the space-1 `u` registers a pack carries: the rows with the uav flag, and the pool (254) with them, as the renderer
/// takes the pool whenever a structure has places.
fn uav_entries(rows: &[[u32; 4]]) -> Vec<u8> {
    let mut e: Vec<u8> = rows.iter().filter(|r| r[3] != 0).map(|r| r[0] as u8).collect();
    if !e.is_empty() { e.push(254) }
    e
}

/// The renderer's rule (`hustler-pc`'s `bindings.rs`, `without_taken_out`): the space-1 registers from 128 up that a program declares
/// are the entries its rows carry, each once. `t` registers run to 251 (252 and up are the system's), `u` to 255. `None` when they agree.
fn gap(cbvs: &[u8], srvs: &[u8], uavs: &[u8], b_entries: &[u8], t_entries: &[u8], u_entries: &[u8]) -> Option<String> {
    let check = |what: &str, named: &[u8], entries: &[u8], last: u8| {
        let mut named: Vec<u8> = named.iter().copied().filter(|r| (128..=last).contains(r)).collect();
        let mut entries = entries.to_vec();
        named.sort_unstable();
        entries.sort_unstable();
        (named != entries || named.windows(2).any(|p| p[0] == p[1])).then(|| format!("registers {what}{named:?} of space 1 with entries for {entries:?}"))
    };
    check("b", cbvs, b_entries, 255).or_else(|| check("t", srvs, t_entries, 251)).or_else(|| check("u", uavs, u_entries, 255))
}

fn face_rays(s: &larp_shader_rays::emit::HostShader, rows: &[[u32; 4]]) -> Vec<u8> {
    let mut o = b"VSH5".to_vec();
    let w = |o: &mut Vec<u8>, v: u32| o.extend(v.to_le_bytes());
    w(&mut o, match s.stage { larp_shader_rays::native::HwStage::Vs => 4, larp_shader_rays::native::HwStage::Ps => 5, larp_shader_rays::native::HwStage::Ms => 6, larp_shader_rays::native::HwStage::Cs => 7, _ => 0 });
    w(&mut o, 0);
    w(&mut o, s.user_data.len() as u32);
    for u in &s.user_data {
        let root = match u.root { larp_shader_rays::native::RootType::Constants => 0, larp_shader_rays::native::RootType::Descriptor => 1, larp_shader_rays::native::RootType::Table => 2, larp_shader_rays::native::RootType::ImmediateSampler => 3, larp_shader_rays::native::RootType::ResourceHeap => 4, larp_shader_rays::native::RootType::SamplerHeap => 5, larp_shader_rays::native::RootType::Other(x) => 6 + x };
        for v in [u.index, u.slot.into(), root, u.dword] { w(&mut o, v) }
    }
    w(&mut o, s.samplers.len() as u32);
    s.samplers.iter().flatten().for_each(|&v| w(&mut o, v));
    w(&mut o, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [a, b, c] = t.address;
        for v in [t.filter, a, b, c, t.mip_lod_bias.to_bits(), t.max_anisotropy, t.comparison, t.border, t.min_lod.to_bits(), t.max_lod.to_bits()] { w(&mut o, v) }
    }
    for l in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] { w(&mut o, l.len() as u32); o.extend(l) }
    w(&mut o, s.root_indexed_views.len() as u32);
    for v in &s.root_indexed_views { for x in [v.table_slot.into(), v.constant_slot.into(), v.constant_dword, v.byte_offset, v.shift.into()] { w(&mut o, x) } }
    w(&mut o, s.half_views.len() as u32);
    for &(a, b) in &s.half_views { w(&mut o, a.into()); w(&mut o, b) }
    w(&mut o, s.half_accesses);
    s.lds_meetings.iter().for_each(|&n| w(&mut o, n));
    w(&mut o, s.constant_reads.len() as u32);
    for &(a, b, c, d) in &s.constant_reads { for v in [a.into(), b, c, d] { w(&mut o, v) } }
    w(&mut o, s.slot_views.len() as u32);
    for &(a, b) in &s.slot_views { w(&mut o, a.into()); w(&mut o, b) }
    w(&mut o, s.promoted_cbvs.len() as u32);
    for &(a, b, c) in &s.promoted_cbvs { for v in [a.into(), b.into(), c] { w(&mut o, v) } }
    w(&mut o, (s.promoted_srvs.len() + rows.len()) as u32);
    for &(a, b, c, d) in &s.promoted_srvs { for v in [a.into(), b.into(), c, d] { w(&mut o, v) } }
    rows.iter().flatten().for_each(|&v| w(&mut o, v));
    w(&mut o, s.promoted_table_srvs.len() as u32);
    for &(a, b, c, d) in &s.promoted_table_srvs { for v in [a.into(), b.into(), c, d.into()] { w(&mut o, v) } }
    w(&mut o, s.promoted_bundle.into());
    w(&mut o, s.promoted_samplers.len() as u32);
    for &(a, b, c, d) in &s.promoted_samplers { for v in [a.into(), b.into(), c, d.into()] { w(&mut o, v) } }
    w(&mut o, s.promoted_table_uavs.len() as u32);
    for &(a, b, c, d) in &s.promoted_table_uavs { for v in [a.into(), b.into(), c, d.into()] { w(&mut o, v) } }
    w(&mut o, u32::from(s.packed_shifts));
    w(&mut o, s.raw_uav_shift_base.into());
    o.extend([0; 32]);
    o
}

fn elements(b: &[u8]) -> u32 {
    larp_shader::Container::parse(b).ok().and_then(|c| c.part(larp_shader::FourCC::OSG1).map(|p| u32_at(p.data, 0))).unwrap_or(0)
}

fn interface(folder: &Path, h: u64) -> Option<String> { std::fs::read_to_string(folder.join(format!("{h:016x}.compute.interface"))).ok() }

/// `larp-gpu`'s `shader_replace::without_translation`: the interface out of the console's layout and the replacement's file.
fn without_translation(container: &[u8], file: &str) -> Result<HostShader, String> {
    let c = larp_shader::Container::parse(container).map_err(|e| e.to_string())?;
    let native = larp_shader::native_programs(c.part(larp_shader::FourCC::DXIL).ok_or("no program")?.data).map_err(|e| e.to_string())?.into_iter().find(|p| p.stage == HwStage::Cs).ok_or("no compute program")?;
    if larp_shader::spill::is_spilled(&native) { return Err("spilled".into()) }
    let mut host = HostShader {
        stage: HwStage::Cs, dxil: vec![], user_data: vec![], samplers: vec![], static_samplers: vec![], root_cbvs: vec![], root_srvs: vec![], root_uavs: vec![],
        root_indexed_views: vec![], half_views: vec![], half_accesses: 0, lds_meetings: [0; 2], constant_reads: vec![], slot_views: vec![], promoted_cbvs: vec![],
        promoted_srvs: vec![], promoted_table_srvs: vec![], promoted_bundle: 0, promoted_samplers: vec![], promoted_table_uavs: vec![], raw_uav_shift_base: 0,
        packed_shifts: false,
    };
    for p in &native.layout {
        match p.root {
            RootType::Constants | RootType::Table => for dword in 0..p.sgprs.max(1) {
                let index = u32::from(p.user_data) + dword;
                if !host.user_data.iter().any(|u| u.index == index) { host.user_data.push(emit::UserData { index, slot: p.slot, root: p.root, dword }) }
            },
            RootType::Descriptor => {
                let kind = native.used.iter().find(|u| u.slot == p.slot && u.root == p.root).map(|u| u.kind);
                match kind { Some(larp_shader::ResourceType::Cbv) => host.root_cbvs.push(p.slot), Some(larp_shader::ResourceType::Srv) => host.root_srvs.push(p.slot), Some(larp_shader::ResourceType::Uav) => host.root_uavs.push(p.slot), _ => return Err("a root view of no kind".into()) }
            }
            RootType::Other(_) => return Err("a parameter of another kind".into()),
            _ => {}
        }
    }
    host.root_srvs.extend([252, 255, 253]);
    for l in file.lines().map(|l| l.split('#').next().unwrap()) {
        let w: Vec<_> = l.split_whitespace().collect();
        match w[..] {
            ["user", n, "group-base"] => host.user_data.push(emit::UserData { index: n.parse().unwrap(), slot: 0, root: RootType::Other(0x104), dword: 0 }),
            ["sampler", _, a, b, c, d, ..] => {
                let words = [a, b, c, d].map(|x| u32::from_str_radix(x, 16).unwrap());
                host.samplers.push(words);
                host.static_samplers.push(emit::StaticSampler::from_words(words));
            }
            _ => {}
        }
    }
    host.user_data.sort_by_key(|u| u.index);
    Ok(host)
}

/// Stages of the pack.
const QUAD: u8 = 0;
const VERTEX: u8 = 1;
const PIXEL: u8 = 2;
const COMPUTE: u8 = 3;
const MESH: u8 = 4;
/// The form of a program that is one half of a pair.
const JOINED: u8 = 2;

/// The programs of the game the renderer can be asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Programs {
    /// Hash and stage of the pack, by rising hash.
    pub all: Vec<(u64, u8)>,
    /// So many containers hold something else: a stage the renderer has no pipeline with, or no program of the console at all.
    pub others: usize,
    /// Containers that do not read, and why.
    pub unreadable: Vec<String>,
}

/// Which programs the file `containers` holds. Their stage is read from the program itself, as the translator reads it.
pub fn programs(containers: &Path) -> Result<Programs, String> {
    let data = std::fs::read(containers).map_err(|e| format!("{}: {e}", containers.display()))?;
    let mut codes = Vec::new();
    let mut at = 8;
    while let Some(n) = data.get(at..at + 4) {
        let n = u32_at(n, 0) as usize;
        let Some(code) = data.get(at + 4..at + 4 + n) else { break };
        codes.push(code);
        at += 4 + n;
    }
    let stage = |code: &[u8]| -> Result<Option<u8>, String> {
        let container = larp_shader::Container::parse(code).map_err(|e| e.to_string())?;
        let Some(part) = container.part(larp_shader::FourCC::DXIL) else { return Ok(None) };
        let found = larp_shader::native_programs(part.data).map_err(|e| e.to_string())?;
        Ok(found.iter().find_map(|p| match p.stage {
            HwStage::Vs => Some(VERTEX),
            HwStage::Ps => Some(PIXEL),
            HwStage::Cs => Some(COMPUTE),
            HwStage::Ms => Some(MESH),
            _ => None,
        }))
    };
    // (Each has to be unpacked for that.)
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let mut out = Programs::default();
    std::thread::scope(|s| {
        let parts: Vec<_> = codes.chunks(codes.len().div_ceil(workers).max(1)).map(|codes| s.spawn(move || codes.iter().map(|code| (hash(code), stage(code))).collect::<Vec<_>>())).collect();
        for (h, stage) in parts.into_iter().flat_map(|part| part.join().unwrap()) {
            match stage {
                Ok(Some(stage)) => out.all.push((h, stage)),
                Ok(None) => out.others += 1,
                Err(why) => out.unreadable.push(format!("{h:016x}: {why}")),
            }
        }
    });
    out.all.sort_unstable();
    out.all.dedup();
    Ok(out)
}

/// For the processes that translate them: hash and stage of each.
pub fn write_programs(path: &Path, programs: &[(u64, u8)]) -> Result<(), String> {
    let bytes: Vec<u8> = programs.iter().flat_map(|(h, stage)| h.to_le_bytes().into_iter().chain([*stage])).collect();
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_programs(path: &Path) -> Result<Vec<(u64, u8)>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (all, rest) = bytes.as_chunks::<9>();
    if !rest.is_empty() || all.iter().any(|p| !(VERTEX..=MESH).contains(&p[8])) {
        return Err(format!("{}: not a list of programs", path.display()));
    }
    Ok(all.iter().map(|p| (u64::from_le_bytes(p[..8].try_into().unwrap()), p[8])).collect())
}

/// Of the game's programs those the pack does not have, a pixel program also where only its form with the quad mask is missing.
pub fn missing(pack: &Path, programs: &[(u64, u8)]) -> Result<Vec<(u64, u8)>, String> {
    use std::io::Read;
    let bad = |why: String| format!("{}: {why}", pack.display());
    let mut file = fs::File::open(pack).map_err(|e| bad(e.to_string()))?;
    let mut head = [0; 16];
    file.read_exact(&mut head).map_err(|e| bad(e.to_string()))?;
    let mut entries = vec![0; 56 * u32_at(&head, 8) as usize];
    file.read_exact(&mut entries).map_err(|e| bad(e.to_string()))?;
    let have: BTreeSet<(u64, u8)> = entries.chunks_exact(56).filter(|e| e[9] == 0).map(|e| (u64::from_le_bytes(e[..8].try_into().unwrap()), e[8])).collect();
    Ok(programs.iter().copied().filter(|&(h, stage)| !have.contains(&(h, stage)) || (stage == PIXEL && !have.contains(&(h, QUAD)))).collect())
}

type Done = BTreeMap<(u64, u8, u8), (Vec<u8>, Vec<u8>)>;
const ITEM_TAG: &[u8; 8] = b"HUPACK01";

/// The translator's identity: a change to any of its sources makes every cached program of the old one stale.
pub fn translator_identity() -> [u8; 32] {
    static IDENTITY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    *IDENTITY.get_or_init(|| {
        let mut h = blake3::Hasher::new();
        for source in larp_shader::sources() {
            h.update(&(source.len() as u64).to_le_bytes());
            h.update(source.as_bytes());
        }
        for source in larp_shader_rays::sources() {
            h.update(&(source.len() as u64).to_le_bytes());
            h.update(source.as_bytes());
        }
        *h.finalize().as_bytes()
    })
}

/// `from`: the identity of the program of another source it is made of ([`Item::identity`]); `None` for the player's copy alone, whose
/// keys stay as they were, so that going back to it needs nothing made again.
fn cache_path(work: &Path, hash: u64, stage: u8, quad: bool, adapter: (u32, u32), from: Option<&[u8; 32]>) -> PathBuf {
    let mut key = blake3::Hasher::new();
    // (v3: the rows of ray views come from the translator that made the code, so v2 entries are wrong.)
    key.update(b"hustler-prepare-pack-item-v3");
    key.update(&translator_identity());
    key.update(&hash.to_le_bytes());
    key.update(&[stage, u8::from(quad)]);
    key.update(&adapter.0.to_le_bytes());
    key.update(&adapter.1.to_le_bytes());
    if let Some(from) = from {
        key.update(b"another source");
        key.update(from);
    }
    work.join(format!("{}.bin", key.finalize().to_hex()))
}

fn read_cached(path: &Path) -> Option<(Vec<u8>, Vec<u8>)> {
    let bytes = fs::read(path).ok()?;
    if bytes.get(..8)? != ITEM_TAG {
        return None;
    }
    let face = u32::from_le_bytes(bytes.get(8..12)?.try_into().ok()?) as usize;
    let code = u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?) as usize;
    if 16usize.checked_add(face)?.checked_add(code)? != bytes.len() {
        return None;
    }
    Some((bytes[16..16 + face].to_vec(), bytes[16 + face..].to_vec()))
}

fn write_cached(path: &Path, face: &[u8], code: &[u8]) -> Result<(), String> {
    let face_len = u32::try_from(face.len()).map_err(|_| "binding data exceeds 4 GiB")?;
    let code_len = u32::try_from(code.len()).map_err(|_| "program exceeds 4 GiB")?;
    let mut bytes = Vec::with_capacity(16 + face.len() + code.len());
    bytes.extend_from_slice(ITEM_TAG);
    bytes.extend(face_len.to_le_bytes());
    bytes.extend(code_len.to_le_bytes());
    bytes.extend_from_slice(face);
    bytes.extend_from_slice(code);
    // A temporary name of this process: two shard processes may finish the same program at once.
    let temporary = path.with_extension(format!("{}.new", std::process::id()));
    fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
    fs::rename(&temporary, path).map_err(|e| e.to_string())
}

pub fn detected_adapter() -> Result<(u32, u32), String> {
    // SAFETY: plain DXGI calls with no pointers kept beyond their use.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| format!("DXGI factory: {e}"))?;
        for index in 0..32 {
            let adapter: IDXGIAdapter1 = match factory.EnumAdapters1(index) {
                Ok(adapter) => adapter,
                Err(_) => break,
            };
            let desc = adapter.GetDesc1().map_err(|e| format!("DXGI adapter {index}: {e}"))?;
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                return Ok((desc.VendorId, desc.DeviceId));
            }
        }
    }
    Err("no hardware adapter was found".into())
}

fn configure_adapter(vendor: u32, device: u32) {
    let amd = vendor == 0x1002;
    let nvidia = vendor == 0x10de;
    let rdna2 = amd && matches!(device, 0x73bf | 0x73df | 0x73ff | 0x7422);
    emit::set_host_amd(amd);
    emit::set_host_nvidia(nvidia);
    emit::set_host_rdna2(rdna2);
    emit::set_host_rx_9000(vendor, device);
    emit::set_host_max_wave(if amd { 64 } else { 32 });
    emit::set_view_heap_limit(999_999);
    emit::set_view_title_limit(606_782);
    emit::set_translator_facts(emit::TranslatorFacts { join_edges: true, kill_exclusions: &[0xc5d4_ff74_b695_d1f2], ..Default::default() });
    // The second translator takes the same host facts (its own statics).
    larp_shader_rays::emit::set_host_amd(amd);
    larp_shader_rays::emit::set_host_nvidia(nvidia);
    larp_shader_rays::emit::set_host_rdna2(rdna2);
    larp_shader_rays::emit::set_host_rx_9000(vendor, device);
    larp_shader_rays::emit::set_host_max_wave(if amd { 64 } else { 32 });
    larp_shader_rays::emit::set_view_heap_limit(999_999);
    larp_shader_rays::emit::set_view_title_limit(606_782);
}

/// The program of another source for `h` at pack stage `stage`, with the interface of its translation and the tables of its files: its
/// code and its rows both from the source. It is refused when the tables and the code disagree either way, when the registers and the
/// entries disagree either way ([`checked`]), or when the card's driver does not compile it.
fn from_source(container: Option<&[u8]>, item: &Item, cache: &Path, card: CardCheck) -> Result<(Vec<u8>, Vec<u8>), String> {
    if let Some(found) = read_cached(cache) {
        return Ok(found);
    }
    let c = container.ok_or("container missing")?;
    // A program written by hand is written for the plain interface: every table by its word, and shifts out of t253.
    let made = std::panic::catch_unwind(|| emit::with_promote_cbvs_disabled(|| emit::translate(c))).map_err(|_| "the translator panics".to_owned())?;
    let mut host = match (made, &item.interface) {
        (Ok(host), _) => host,
        (Err(e), Some(file)) => without_translation(c, file).map_err(|why| format!("no interface: {why}; {e}"))?,
        (Err(e), None) => return Err(format!("does not translate: {e}")),
    };
    sidecar::apply(&mut host, &item.code, &item.files)?;
    let (rows, why) = checked(&host);
    if let Some(why) = why {
        return Err(why);
    }
    let code = std::mem::take(&mut host.dxil);
    let binding = face(&host, &rows);
    card(&binding, &code).map_err(|e| format!("the card does not compile it: {e}"))?;
    write_cached(cache, &binding, &code)?;
    Ok((binding, code))
}

/// Which program each thread of a [`build`] is at, and how many looks at it ago it began. (Looks and no clock: a PC that slept in between has not
/// worked on it.) The translator cannot be stopped from outside, so whoever finds one at a program for too long ends the process and leaves that
/// program out.
#[derive(Default)]
pub struct Watch(Mutex<HashMap<std::thread::ThreadId, (u64, u32)>>);

struct At<'a>(&'a Watch);

impl Watch {
    fn at(&self, hash: u64) -> At<'_> {
        self.0.lock().unwrap().insert(std::thread::current().id(), (hash, 0));
        At(self)
    }

    /// One look, to be taken at even intervals: a program that some thread was at in this and `most - 1` looks before.
    pub fn look(&self, most: u32) -> Option<u64> {
        let mut all = self.0.lock().unwrap();
        all.values_mut().for_each(|p| p.1 += 1);
        all.values().filter(|p| p.1 >= most).max_by_key(|p| p.1).map(|p| p.0)
    }
}

impl Drop for At<'_> {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().remove(&std::thread::current().id());
    }
}

/// Translates `part` of the programs in `paths.programs` into the pack `paths.output`. No list of pipelines has a say in it: whatever the game
/// may ask for is there. `forms`: the joined mesh programs the renderer looks for, each as the mesh program and the key of the form. With `fallback`, a program of that
/// source takes the place of the translation where [`Choice::verdict`] allows it and [`from_source`] takes it; the rest come from the
/// player's copy.
pub fn build(
    paths: &PackPaths,
    part: Range<usize>,
    forms: &[(u64, u64)],
    adapter: (u32, u32),
    workers: usize,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) -> bool + Sync),
    fallback: Option<&Choice>,
    card: CardCheck,
    watch: &Watch,
) -> Result<PackReport, String> {
    let family = Family::of_vendor(adapter.0);
    let counts = Mutex::new(Counts::default());
    configure_adapter(adapter.0, adapter.1);
    let work_dir = paths.work.clone();
    fs::create_dir_all(&work_dir).map_err(|e| format!("{}: {e}", work_dir.display()))?;
    let data = std::fs::read(&paths.containers).map_err(|e| format!("{}: {e}", paths.containers.display()))?;
    let (mut at, mut all) = (8, HashMap::new());
    while at + 4 <= data.len() {
        let n = u32_at(&data, at) as usize;
        let Some(b) = data.get(at + 4..at + 4 + n) else { break };
        all.insert(hash(b), b);
        at += 4 + n;
    }
    let every = read_programs(&paths.programs)?;
    let mine = every.get(part.clone()).ok_or_else(|| format!("programs {part:?} of {}", every.len()))?;
    let (done, failed) = (Mutex::new(Done::new()), Mutex::new(BTreeMap::<String, Vec<String>>::new()));
    let fail = |why: String, what: String| failed.lock().unwrap().entry(why).or_default().push(what);
    // (Stages of the pack: quad 0, vertex 1, pixel 2, compute 3, mesh 4.)
    let work: Vec<(u64, u8, bool)> = mine.iter().flat_map(|&(h, to)| [Some((h, to, false)), (to == PIXEL).then_some((h, QUAD, true))].into_iter().flatten()).collect();
    let next = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    if !progress(0, work.len()) {
        cancel.store(true, Ordering::Release);
    }
    std::thread::scope(|s| for _ in 0..workers.max(1).min(work.len().max(1)) { std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || while !cancel.load(Ordering::Acquire) && let Some(&(h, stage, quad)) = work.get(next.fetch_add(1, Relaxed)) {
        let _at = watch.at(h);
        let cache = cache_path(&work_dir, h, stage, quad, adapter, None);
        if !quad && let Some((item, verdict)) = fallback.and_then(|choice| choice.verdict(h, stage, family)) {
            match verdict {
                Verdict::KnownBad(why) => {
                    counts.lock().unwrap().known_bad_skipped += 1;
                    fail("(note) known bad in the other source, not taken".into(), format!("{h:016x} {stage}: {why}"));
                }
                Verdict::LeftOut => counts.lock().unwrap().left_out += 1,
                Verdict::Take { experimental } => {
                    let from = cache_path(&work_dir, h, stage, false, adapter, Some(&item.identity));
                    match from_source(all.get(&h).copied(), item, &from, card) {
                        Ok((face, code)) => {
                            {
                                let mut counts = counts.lock().unwrap();
                                if item.rays() { counts.rays_taken += 1 } else { counts.others_taken += 1 }
                                if experimental { counts.experimental_taken += 1 }
                            }
                            if experimental {
                                fail("(note) experimental: from the other source, not yet seen with this renderer".into(), format!("{h:016x} {stage}"));
                            }
                            done.lock().unwrap().insert((h, stage, 0), (face, code));
                            let n = completed.fetch_add(1, Relaxed) + 1;
                            if !progress(n, work.len()) {
                                cancel.store(true, Ordering::Release);
                            }
                            continue;
                        }
                        Err(why) => {
                            counts.lock().unwrap().kept_own += 1;
                            fail("(note) kept own: the other source's program fails a check".into(), format!("{h:016x} {stage}: {why}"));
                        }
                    }
                }
            }
        }
        if let Some((face, code)) = read_cached(&cache) {
            done.lock().unwrap().insert((h, stage, 0), (face, code));
            let n = completed.fetch_add(1, Relaxed) + 1;
            if !progress(n, work.len()) {
                cancel.store(true, Ordering::Release);
            }
            continue;
        }
        let Some(c) = all.get(&h).copied() else {
            fail("container missing".into(), format!("{h:016x} {stage}"));
            let done = completed.fetch_add(1, Relaxed) + 1;
            if !progress(done, work.len()) {
                cancel.store(true, Ordering::Release);
            }
            continue;
        };
        let made = std::panic::catch_unwind(|| if quad { emit::translate_quad_masked(c) } else { emit::translate(c) });
        let Ok(made) = made else { fail("panics".into(), format!("{h:016x} {stage}")); continue };
        let first = match made {
            Ok(host) => Ok(host),
            Err(e) if interface(&paths.views, h).is_some() => match without_translation(c, &interface(&paths.views, h).unwrap()) {
                Ok(host) => Ok(host),
                Err(why) => { fail("no interface".into(), format!("{h:016x} {stage}: {why}; {e}")); continue }
            },
            Err(e) => Err(e.to_string()),
        };
        // A translation that fails, or whose registers its rows do not fill (our translator then walks console memory, which the renderer
        // has not), gives way to the second translator's, whose rows come from its own words.
        let gapped = first.as_ref().ok().map(|host| checked(host).1);
        if !matches!(gapped, Some(None)) {
            if let Ok(second) = larp_shader_rays::emit::translate(c) {
                let (rows, why) = checked_rays(&second);
                if why.is_none() {
                    fail("(note) second translator".into(), format!("{h:016x} {stage}: rows {rows:?}"));
                    let code = second.dxil.clone();
                    let binding = face_rays(&second, &rows);
                    if let Err(err) = write_cached(&cache, &binding, &code) {
                        fail("(note) cache write failed".into(), format!("{}: {err}", cache.display()));
                    }
                    done.lock().unwrap().insert((h, stage, 0), (binding, code));
                    let n = completed.fetch_add(1, Relaxed) + 1;
                    if !progress(n, work.len()) {
                        cancel.store(true, Ordering::Release);
                    }
                    continue;
                }
            }
        }
        let mut host = match first {
            Ok(host) => host,
            Err(e) => { fail("does not translate".into(), format!("{h:016x} {stage}: {e}")); continue }
        };
        let (rows, why) = checked(&host);
        if let Some(why) = why {
            fail("registers and entries disagree".into(), format!("{h:016x} {stage}: {why}"));
        }
        if !rows.is_empty() {
            fail("(note) rows from our translator".into(), format!("{h:016x} {stage}: rows {rows:?}"));
        }
        let code = std::mem::take(&mut host.dxil);
        let binding = face(&host, &rows);
        if let Err(e) = write_cached(&cache, &binding, &code) {
            fail("(note) cache write failed".into(), format!("{}: {e}", cache.display()));
        }
        done.lock().unwrap().insert((h, stage, 0), (binding, code));
        let n = completed.fetch_add(1, Relaxed) + 1;
        if !progress(n, work.len()) {
            cancel.store(true, Ordering::Release);
        }
    }).unwrap(); });
    if cancel.load(Ordering::Acquire) {
        return Err("canceled".into());
    }
    // Mesh programs that hand on more than their usual form does, and the pixel programs that may stand behind them: which do is seen by what they
    // take, for any pixel program with the same inputs asks for the same form.
    let wide: Vec<(u64, &[u8], u64)> = forms.iter().filter_map(|&(m, key)| Some((m, *all.get(&m)?, key))).collect();
    let fits = |m: u64, mesh: &[u8], key: u64, pixel: &[u8]| emit::link_key(mesh, pixel).is_ok_and(|digest| m ^ digest == key);
    let linked = Mutex::new(Done::new());
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| for _ in 0..workers.max(1).min(mine.len().max(1)) { std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || while !cancel.load(Ordering::Acquire) && let Some(&(h, stage)) = mine.get(next.fetch_add(1, Relaxed)) {
        let _at = watch.at(h);
        let Some(&own) = all.get(&h) else { continue };
        if stage == PIXEL && wide.iter().any(|&(m, mesh, key)| fits(m, mesh, key, own)) {
            for quad in [false, true] {
                match std::panic::catch_unwind(|| emit::link_pixel(own, quad, false)) {
                    Ok(Ok(made)) => { linked.lock().unwrap().insert((h, if quad { QUAD } else { PIXEL }, JOINED), (vec![], made.dxil)); }
                    Ok(Err(e)) => fail("a pixel program does not join".into(), format!("{h:016x}: {e}")),
                    Err(_) => fail("a pixel program does not join".into(), format!("{h:016x}: the translator panics")),
                }
            }
        }
        if stage != MESH { continue }
        let Some(usual) = done.lock().unwrap().get(&(h, MESH, 0)).map(|d| d.1.clone()) else { continue };
        let mut keys = wide.iter().filter(|w| w.0 == h).map(|w| w.2).peekable();
        if keys.peek().is_none() && elements(own) > elements(&usual) {
            fail("(note) a mesh program hands on more than its usual form, and the renderer knows no other form of it".into(), format!("{h:016x} {stage}"));
        }
        for key in keys {
            let pixel = every.iter().filter(|p| p.1 == PIXEL).filter_map(|p| all.get(&p.0)).find(|pixel| fits(h, own, key, pixel));
            let why = match pixel.map(|pixel| std::panic::catch_unwind(|| emit::link_mesh(own, &usual, pixel, false))) {
                Some(Ok(Ok(Some(made)))) => {
                    linked.lock().unwrap().insert((key, MESH, JOINED), (vec![], made.dxil));
                    continue;
                }
                Some(Ok(Ok(None))) => "its usual form hands on all".to_owned(),
                Some(Ok(Err(e))) => e.to_string(),
                Some(Err(_)) => "the translator panics".to_owned(),
                None => "no pixel program takes what it hands on".to_owned(),
            };
            fail("a mesh program does not join".into(), format!("{h:016x} {key:016x}: {why}"));
        }
    }).unwrap(); });
    if cancel.load(Ordering::Acquire) {
        return Err("canceled".into());
    }
    let linked = linked.into_inner().unwrap();
    let keys: Vec<String> = linked.keys().filter(|k| k.1 == MESH).map(|k| format!("{:016x}", k.0)).collect();
    let mut done = done.into_inner().unwrap();
    done.extend(linked);
    let failures = failed.into_inner().unwrap().into_iter().map(|(reason, entries)| PackFailure { reason, entries }).collect();
    let bytes = write_pack(&paths.output, &done)?;
    Ok(PackReport { programs: done.len(), bytes, joined_keys: keys, failures, counts: counts.into_inner().unwrap() })
}

/// Writes a pack in the renderer's layout (see `hustler-pc`'s `render/pack.rs`) atomically, and returns its size.
pub fn write_pack(output: &Path, done: &Done) -> Result<usize, String> {
    let mut out = b"HUSTLER2".to_vec();
    out.extend((done.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    let mut at = (16 + 56 * done.len()) as u64;
    for ((h, s, f), (face, code)) in done {
        out.extend(h.to_le_bytes());
        out.extend([*s, *f, 0, 0]);
        out.extend((code.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0; 24]);
        out.extend((face.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        at += (face.len() + code.len()) as u64;
    }
    for (face, code) in done.values() { out.extend(face); out.extend(code) }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let temp = output.with_extension("pack-new");
    std::fs::write(&temp, &out).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, output).map_err(|e| format!("{}: {e}", output.display()))?;
    Ok(out.len())
}

/// The programs of a pack written by [`write_pack`], by key.
pub fn read_pack(path: &Path) -> Result<Done, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let bad = |why: &str| format!("{}: {why}", path.display());
    if bytes.get(..8) != Some(b"HUSTLER2".as_slice()) {
        return Err(bad("not a pack"));
    }
    let n = u32_at(&bytes, 8) as usize;
    let mut done = Done::new();
    for i in 0..n {
        let e = bytes.get(16 + 56 * i..16 + 56 * (i + 1)).ok_or_else(|| bad("truncated entry table"))?;
        let h = u64::from_le_bytes(e[0..8].try_into().unwrap());
        let (s, f) = (e[8], e[9]);
        let code_len = u32_at(e, 12) as usize;
        let at = u64::from_le_bytes(e[16..24].try_into().unwrap()) as usize;
        let face_len = u32_at(e, 48) as usize;
        let face = bytes.get(at..at + face_len).ok_or_else(|| bad("truncated binding data"))?;
        let code = bytes.get(at + face_len..at + face_len + code_len).ok_or_else(|| bad("truncated code"))?;
        done.insert((h, s, f), (face.to_vec(), code.to_vec()));
    }
    Ok(done)
}

/// Joins packs made by shard processes into one pack. The first pack that has a key keeps it.
pub fn merge_packs(parts: &[PathBuf], output: &Path) -> Result<usize, String> {
    let mut all = Done::new();
    for part in parts {
        for (key, value) in read_pack(part)? {
            all.entry(key).or_insert(value);
        }
    }
    write_pack(output, &all)
}

#[cfg(test)]
mod row_tests {
    use super::{gap, rows_of};

    /// The words the second translator gives 08e50a381bf0a55d: two structures, the first with places.
    #[test]
    fn rows_follow_the_translator_words() {
        let words = [(0x101, 1, 32), (0x105, 1, 32), (0x106, 1, 56)];
        assert_eq!(rows_of(words.into_iter(), &[248, 254]), vec![[248, 1, 4, 1], [249, 1, 7, 0]]);
    }

    /// Both ways: a register with no entry and an entry with no register are each refused.
    #[test]
    fn gap_follows_the_renderer_rule() {
        assert_eq!(gap(&[], &[128, 248], &[], &[], &[128], &[]).as_deref(), Some("registers t[128, 248] of space 1 with entries for [128]"));
        assert_eq!(gap(&[], &[128], &[], &[], &[128, 248], &[]).as_deref(), Some("registers t[128] of space 1 with entries for [128, 248]"));
        assert_eq!(gap(&[], &[], &[253], &[], &[], &[]).as_deref(), Some("registers u[253] of space 1 with entries for []"));
        assert_eq!(gap(&[128], &[], &[], &[], &[], &[]).as_deref(), Some("registers b[128] of space 1 with entries for []"));
        assert_eq!(gap(&[128], &[248, 252], &[248, 254], &[128], &[248], &[248, 254]), None);
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;
    use crate::sidecar::Files;
    use larp_shader::emit::sites::USER_RTAS;

    /// A container whose `PSV0` part says it binds these `(kind, space, register, resource kind)`, and nothing else in it.
    fn code_binding(binds: &[(u32, u32, u32, u32)]) -> Vec<u8> {
        let mut psv = Vec::new();
        for v in [0u32, binds.len() as u32, 24] { psv.extend(v.to_le_bytes()) }
        for &(kind, space, register, resource) in binds {
            for v in [kind, space, register, register, resource, 0] { psv.extend(v.to_le_bytes()) }
        }
        let mut out = b"DXBC".to_vec();
        out.extend([0; 16]);
        out.extend([1, 0, 0, 0]);
        let total = 0x20 + 4 + 8 + psv.len();
        out.extend((total as u32).to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend(0x24u32.to_le_bytes());
        out.extend(b"PSV0");
        out.extend((psv.len() as u32).to_le_bytes());
        out.extend(psv);
        out
    }

    fn host() -> HostShader {
        HostShader {
            stage: HwStage::Cs, dxil: vec![], user_data: vec![], samplers: vec![], static_samplers: vec![], root_cbvs: vec![], root_srvs: vec![], root_uavs: vec![],
            root_indexed_views: vec![], half_views: vec![], half_accesses: 0, lds_meetings: [0; 2], constant_reads: vec![], slot_views: vec![], promoted_cbvs: vec![],
            promoted_srvs: vec![], promoted_table_srvs: vec![], promoted_bundle: 0, promoted_samplers: vec![], promoted_table_uavs: vec![], raw_uav_shift_base: 0,
            packed_shifts: false,
        }
    }

    fn views(text: &str) -> Files {
        Files { views: Some(text.into()), ..Files::default() }
    }

    /// A structure the code reads at t248, space 1.
    const READS_T248: (u32, u32, u32, u32) = (4, 1, 248, 16);

    /// Code and rows from the source: the row of view 0 is the file's, and registers and entries agree both ways.
    #[test]
    fn a_ray_program_takes_its_code_and_its_rows_from_the_source() {
        let code = code_binding(&[READS_T248]);
        let mut h = host();
        sidecar::apply(&mut h, &code, &views("0 1 32\n")).unwrap();
        let (rows, why) = checked(&h);
        assert_eq!((rows, why), (vec![[248, 1, 4, 0]], None));
        assert_eq!(h.dxil, code);
    }

    #[test]
    fn a_view_the_translation_walks_that_the_file_does_not_declare_is_refused() {
        let mut h = host();
        h.user_data.push(emit::UserData { index: 0, slot: 1, root: RootType::Other(USER_RTAS + 1), dword: 40 });
        let why = sidecar::apply(&mut h, &code_binding(&[READS_T248]), &views("0 1 32\n")).unwrap_err();
        assert_eq!(why, "structure view 1 of the translation is not in the .views file");
    }

    #[test]
    fn code_that_reads_a_structure_the_file_does_not_give_is_refused() {
        let mut h = host();
        let why = sidecar::apply(&mut h, &code_binding(&[READS_T248, (4, 1, 249, 16)]), &views("0 1 32\n")).unwrap_err();
        assert!(why.starts_with("the code binds register 249..249 space 1"), "{why}");
    }

    #[test]
    fn a_structure_the_file_gives_that_the_code_does_not_read_is_refused() {
        let mut h = host();
        let why = sidecar::apply(&mut h, &code_binding(&[READS_T248]), &views("0 1 32\n1 1 40\n")).unwrap_err();
        assert_eq!(why, "the tables give the structure t249, which the code does not read");
    }

    #[test]
    fn the_file_and_the_translation_must_agree_on_where_a_view_is() {
        let mut h = host();
        h.user_data.push(emit::UserData { index: 0, slot: 1, root: RootType::Other(USER_RTAS), dword: 40 });
        let why = sidecar::apply(&mut h, &code_binding(&[READS_T248]), &views("0 1 32\n")).unwrap_err();
        assert!(why.starts_with("structure view 0 at root parameter 1 dword 32"), "{why}");
    }

    /// A known bad program is never taken, even where its code and tables agree and the card would compile it.
    #[test]
    fn a_known_bad_program_that_compiles_is_still_not_taken() {
        use crate::source::{Choice, Kind, Source, Use, parse_list};
        let bad = 0x191e_caed_66ee_a3b1;
        let item = Item { code: code_binding(&[READS_T248]), files: views("0 1 32\n"), interface: None, identity: [7; 32], content: String::new() };
        let mut h = host();
        sidecar::apply(&mut h, &item.code, &item.files).unwrap();
        assert_eq!(checked(&h).1, None);
        let choice = Choice {
            source: Source { kind: Kind::Folder, folder: PathBuf::new(), items: BTreeMap::from([((bad, 3), item)]) },
            use_: Use::Rays,
            only: Some([bad].into()),
            not: Default::default(),
            list: parse_list(crate::source::LIST).unwrap(),
        };
        assert!(matches!(choice.verdict(bad, 3, Family::Nvidia), Some((_, Verdict::KnownBad(_)))));
    }

    /// The key of a program of the player's copy stays as it was; one of another source has its own, by the content of that program.
    #[test]
    fn another_source_has_its_own_cache_keys() {
        let work = Path::new("w");
        let own = cache_path(work, 1, 3, false, (0x1002, 0x7550), None);
        assert_eq!(own, cache_path(work, 1, 3, false, (0x1002, 0x7550), None));
        let a = cache_path(work, 1, 3, false, (0x1002, 0x7550), Some(&[1; 32]));
        assert_ne!(own, a);
        assert_ne!(a, cache_path(work, 1, 3, false, (0x1002, 0x7550), Some(&[2; 32])));
    }

    /// A console container with one program of `slot` (its place in the native part's table) that ends at once. `mark` makes it another one.
    fn container(slot: usize, mark: u8) -> Vec<u8> {
        const RECORD: usize = 0x70;
        const CODE: usize = 0x2000;
        let mut payload = vec![0u8; CODE + 4];
        payload[..8].copy_from_slice(&6u64.to_le_bytes());
        for at in [0x08, 0x10, 0x18, 0x20, 0x28, 0x30, 0x48, 0x60] {
            payload[at..at + 8].copy_from_slice(&0xDEAD_BEEF_DEAD_BEEFu64.to_le_bytes());
        }
        payload[slot..slot + 8].copy_from_slice(&(RECORD as u64).to_le_bytes());
        payload[RECORD..RECORD + 8].copy_from_slice(&(CODE as u64).to_le_bytes());
        payload[RECORD + 8..RECORD + 16].copy_from_slice(&4u64.to_le_bytes());
        payload[RECORD + 0x14] = 1 << 5;
        payload[RECORD + 0x50] = 4;
        if slot == 0x60 {
            for n in 0..3 {
                let at = RECORD + 0x54 + 0x28 + 4 * n;
                payload[at] = 8;
            }
        }
        // s_endpgm
        payload[CODE..].copy_from_slice(&0xBF81_0000u32.to_le_bytes());
        let fssm = [&b"FSSM"[..], &0x101u32.to_le_bytes(), &(payload.len() as u64).to_le_bytes(), &payload].concat();
        // A zlib stream with one stored block.
        let (mut a, mut b) = (1u32, 0u32);
        for byte in &fssm {
            a = (a + u32::from(*byte)) % 65521;
            b = (b + a) % 65521;
        }
        let len = fssm.len() as u16;
        let packed = [&[0x78, 0x01, 1][..], &len.to_le_bytes(), &(!len).to_le_bytes(), &fssm, &(b << 16 | a).to_be_bytes()].concat();
        let xbch = [&b"XBCH"[..], &3u32.to_le_bytes(), &(packed.len() as u64).to_le_bytes(), &(fssm.len() as u64).to_le_bytes(), &packed].concat();
        let words = |all: &[u32]| all.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        let dxil = [&[0; 0x18][..], b"XDAT", &words(&[1, 0, 0x0d, 0x30, xbch.len() as u32]), &xbch].concat();
        let size = 0x20 + 4 + 8 + dxil.len();
        [&b"DXBC"[..], &[mark; 16], &words(&[1, size as u32, 1, 0x24]), b"DXIL", &words(&[dxil.len() as u32]), &dxil].concat()
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hustler-prepare-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn containers(path: &Path, all: &[Vec<u8>]) {
        let records = all.iter().flat_map(|code| (code.len() as u32).to_le_bytes().into_iter().chain(code.iter().copied()));
        std::fs::write(path, b"VICPSHD1".iter().copied().chain(records).collect::<Vec<u8>>()).unwrap();
    }

    #[test]
    fn the_games_programs_are_those_of_its_containers_with_the_stage_they_have() {
        let folder = folder("programs");
        let file = folder.join("containers.bin");
        let (vertex, pixel, compute, mesh, hull) = (container(0x28, 1), container(0x30, 2), container(0x60, 3), container(0x48, 4), container(0x10, 5));
        let mut damaged = container(0x60, 6);
        let last = damaged.len() - 1;
        damaged[last] ^= 0xff;
        containers(&file, &[vertex.clone(), hull, compute.clone(), damaged.clone(), pixel.clone(), b"DXBC".to_vec(), mesh.clone()]);
        let found = programs(&file).unwrap();
        let mut expected = vec![(hash(&vertex), VERTEX), (hash(&pixel), PIXEL), (hash(&compute), COMPUTE), (hash(&mesh), MESH)];
        expected.sort_unstable();
        assert_eq!((&found.all, found.others, found.unreadable.len()), (&expected, 1, 2), "{:?}", found.unreadable);
        assert!(found.unreadable.iter().any(|why| why.starts_with(&format!("{:016x}", hash(&damaged)))));
        let list = folder.join("programs");
        write_programs(&list, &found.all).unwrap();
        assert_eq!(read_programs(&list).unwrap(), expected);
        std::fs::write(&list, b"VICPSOS1").unwrap();
        assert!(read_programs(&list).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// In one go or in parts, the pack has every program of the game.
    #[test]
    fn the_pack_has_every_program_of_the_game_however_it_is_divided() {
        let folder = folder("whole");
        let codes: Vec<_> = (0..7).map(|mark| container(if mark == 3 { 0x30 } else { 0x60 }, mark)).collect();
        containers(&folder.join("containers.bin"), &codes);
        let all = programs(&folder.join("containers.bin")).unwrap().all;
        assert_eq!(all.len(), 7);
        write_programs(&folder.join("programs"), &all).unwrap();
        let build = |name: &str, part: Range<usize>| {
            let paths = PackPaths {
                containers: folder.join("containers.bin"),
                programs: folder.join("programs"),
                views: folder.join("none"),
                compiled: folder.join("none"),
                output: folder.join(name),
                work: folder.join(format!("work-{name}")),
            };
            let report = build(&paths, part, &[], (0x1002, 0x7550), 2, &AtomicBool::new(false), &|_, _| true, None, &|_, _| Ok(()), &Watch::default()).unwrap();
            assert!(report.failures.iter().all(|f| f.reason.starts_with("(note)")), "{:?}", report.failures);
            paths.output
        };
        let whole = build("whole.pack", 0..7);
        assert_eq!(missing(&whole, &all).unwrap(), []);
        let first = build("first.pack", 0..3);
        assert_eq!(missing(&first, &all).unwrap(), all[3..], "what is not there is named");
        let parts = [first, build("second.pack", 3..7)];
        merge_packs(&parts, &folder.join("joined.pack")).unwrap();
        assert!(std::fs::read(&whole).unwrap() == std::fs::read(folder.join("joined.pack")).unwrap());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_program_that_takes_too_long_is_named_and_a_finished_one_is_not() {
        let watch = Watch::default();
        let first = watch.at(7);
        assert_eq!((watch.look(3), watch.look(3)), (None, None));
        std::thread::scope(|s| {
            s.spawn(|| {
                let _second = watch.at(8);
                assert_eq!(watch.look(3), Some(7), "the one that has been there longest");
            });
        });
        drop(first);
        assert_eq!(watch.look(1), None);
        let _again = watch.at(7);
        assert_eq!(watch.look(2), None, "it begins anew");
    }

    #[test]
    fn a_pixel_program_without_its_quad_mask_form_counts_as_missing() {
        let folder = folder("missing");
        let pack = folder.join("a.pack");
        let one = || (vec![1u8], vec![2u8]);
        let done = Done::from([((7, PIXEL, 0), one()), ((8, PIXEL, 0), one()), ((8, QUAD, 0), one()), ((9, MESH, JOINED), one())]);
        write_pack(&pack, &done).unwrap();
        assert_eq!(missing(&pack, &[(7, PIXEL), (8, PIXEL), (9, MESH)]).unwrap(), [(7, PIXEL), (9, MESH)]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
