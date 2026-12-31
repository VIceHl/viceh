// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of pipelines a release brings, so that nobody has to record one first.
//!
//! A record says how the game asks for a pipeline: the hashes of its programs, and Direct3D's settings as numbers. The renderer writes
//! down what the game passes (`hustler-pc`, `render/created.rs`), with the unused bytes between the settings, and those may hold anything.
//! So a record only gets into a release after [`plain`]: every byte is a number of a known field within the range Direct3D gives it, a
//! usual name of a vertex input, or an unused byte, which becomes nought. A record with anything else is left out.
//!
//! The file: [`TAG`], the BLAKE3 of the game's executable it was recorded with, its version (u32, little endian), the BLAKE3 of the rest,
//! and the rest, which is a list as the renderer writes it. The source keeps that file packed ([`packed`]) as `apps/game/pipelines.list.z`, and
//! `hustler.exe` is built with it.
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

const PACKED: &[u8; 8] = b"VICPSLZ1";
/// The most a list unpacks to: some four times what 99,000 pipelines take.
const MOST: usize = 256 << 20;
const TAG: &[u8; 8] = b"VICPSLS1";
const RECORDS: &[u8; 8] = b"VICPSOS1";
const HEAD: usize = 8 + 32 + 4 + 32;

/// Names of vertex inputs every Direct3D program uses. Any other might be the game's own.
const NAMES: [&str; 11] = ["POSITION", "POSITIONT", "NORMAL", "TANGENT", "BINORMAL", "BITANGENT", "COLOR", "TEXCOORD", "BLENDWEIGHT", "BLENDINDICES", "PSIZE"];
/// The numbers of the stages the pack has.
const STAGES: [(u8, &str); 4] = [(0, "vertex"), (1, "pixel"), (5, "compute"), (7, "mesh")];
const COMPUTE: u8 = 5;

/// What one word (four bytes) of a setting may be.
#[derive(Clone, Copy)]
enum Word {
    /// Up to this number.
    Most(u32),
    /// Direct3D's topology types, and the two the console has besides: rectangles and quads.
    Topology,
    /// Any number: a mask or a depth bias.
    Any,
    Float,
    /// Two bytes that say something, and two unused ones.
    Masks,
    /// One byte up to 15, and three unused ones.
    Colors,
    Unused,
}
use Word::{Any, Colors, Float, Masks, Most, Topology, Unused};

const YES: Word = Most(1);
const FORMAT: Word = Most(191);
const TARGET: [Word; 10] = [YES, YES, Most(21), Most(21), Most(5), Most(21), Most(21), Most(5), Most(15), Colors];
const DEPTH: [Word; 13] = [YES, YES, Most(8), YES, Masks, Most(8), Most(8), Most(8), Most(8), Most(8), Most(8), Most(8), Most(8)];

/// The name and the words of a setting, by its type in a pipeline state stream.
fn setting(kind: u32) -> Option<(&'static str, Vec<Word>)> {
    Some(match kind {
        8 => ("blend", [YES, YES].into_iter().chain(std::iter::repeat_n(TARGET, 8).flatten()).chain([Unused]).collect()),
        9 => ("sample mask", vec![Any]),
        10 => ("rasterizer", vec![Most(3), Most(3), YES, Any, Float, Float, YES, YES, YES, Most(16), YES]),
        11 => ("depth and stencil", DEPTH.to_vec()),
        13 => ("strip cut", vec![Most(2)]),
        14 => ("topology", vec![Topology]),
        15 => ("target formats", std::iter::repeat_n(FORMAT, 8).chain([Most(8)]).collect()),
        16 => ("depth format", vec![FORMAT]),
        17 => ("samples", vec![Most(16), Most(16), Unused]),
        21 => ("depth, stencil and bounds", DEPTH.into_iter().chain([YES, Unused]).collect()),
        _ => return None,
    })
}
/// The vertex inputs, which the renderer writes out itself.
const INPUTS: u32 = 12;

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (head, rest) = self.0.split_at_checked(n).ok_or("a record that ends too early")?;
        self.0 = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn word(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("four bytes")))
    }
}

/// The record with its unused bytes set to nought, and what it says in words. An error if any byte is none of what a record may hold.
fn read(record: &[u8]) -> Result<(Vec<u8>, String), String> {
    let mut r = Reader(record);
    let (mut out, mut says) = (Vec::with_capacity(record.len()), String::new());
    let programs = r.byte()?;
    if !(1..=2).contains(&programs) {
        return Err(format!("{programs} programs"));
    }
    out.push(programs);
    let mut compute = false;
    for _ in 0..programs {
        let stage = r.byte()?;
        let (_, name) = STAGES.iter().find(|(n, _)| *n == stage).ok_or_else(|| format!("a program of stage {stage}"))?;
        compute |= stage == COMPUTE;
        let hash = r.take(8)?;
        out.push(stage);
        out.extend(hash);
        let _ = write!(says, "{name} {:016x}; ", u64::from_le_bytes(hash.try_into().expect("eight bytes")));
    }
    let passed_as = r.byte()?;
    if passed_as != u8::from(!compute) || (compute && (programs != 1 || !r.0.is_empty())) {
        return Err("a compute program with settings, or others without".into());
    }
    out.push(passed_as);
    let mut seen = HashSet::new();
    while !r.0.is_empty() {
        let (kind, len) = (r.word()?, r.word()?);
        let mut part = Reader(r.take(len as usize)?);
        if !seen.insert(kind) {
            return Err(format!("two settings of type {kind}"));
        }
        out.extend(kind.to_le_bytes());
        out.extend(len.to_le_bytes());
        if kind == INPUTS {
            inputs(&mut part, &mut out, &mut says)?;
        } else {
            let (name, words) = setting(kind).ok_or_else(|| format!("a setting of type {kind}"))?;
            let _ = write!(says, "{name}");
            for word in words {
                let n = part.word().map_err(|_| format!("{len} bytes of {name}"))?;
                let (n, ok) = match word {
                    Most(most) => (n, n <= most),
                    Topology => (n, matches!(n, 0..=4 | 19 | 32)),
                    Any => (n, true),
                    Float => (n, f32::from_bits(n).is_finite()),
                    Masks => (n & 0xffff, true),
                    Colors => (n & 0xff, n & 0xff <= 15),
                    Unused => (0, true),
                };
                if !ok {
                    return Err(format!("{name}: a number out of range"));
                }
                out.extend(n.to_le_bytes());
                let _ = match word {
                    Float => write!(says, " {}", f32::from_bits(n)),
                    Unused => Ok(()),
                    _ => write!(says, " {n}"),
                };
            }
            says.push_str("; ");
        }
        if !part.0.is_empty() {
            return Err(format!("{len} bytes for a setting of type {kind}"));
        }
    }
    Ok((out, says))
}

fn inputs(part: &mut Reader, out: &mut Vec<u8>, says: &mut String) -> Result<(), String> {
    let n = part.word()?;
    if n > 32 {
        return Err(format!("{n} vertex inputs"));
    }
    out.extend(n.to_le_bytes());
    says.push_str("vertex inputs");
    for _ in 0..n {
        let len = part.word()?;
        let name = part.take(len as usize)?;
        let known = NAMES.iter().find(|k| k.as_bytes().eq_ignore_ascii_case(name)).ok_or("a vertex input of another name than Direct3D's usual ones")?;
        out.extend(len.to_le_bytes());
        out.extend(name);
        let _ = write!(says, " {known}");
        for (what, most) in [("index", 31), ("format", 191), ("slot", 31), ("offset", 4096), ("each", 1), ("step", 1 << 20)] {
            let n = part.word()?;
            // (The one offset beyond: behind the input before it.)
            if n > most && !(what == "offset" && n == u32::MAX) {
                return Err(format!("a vertex input's {what}: {n}"));
            }
            out.extend(n.to_le_bytes());
            let _ = write!(says, " {n}");
        }
    }
    says.push_str("; ");
    Ok(())
}

/// The record as a release may bring it. An error says what it holds besides hashes and settings.
pub fn plain(record: &[u8]) -> Result<Vec<u8>, String> {
    read(record).map(|(plain, _)| plain)
}

/// The record's fields, for a person.
pub fn describe(record: &[u8]) -> Result<String, String> {
    read(record).map(|(_, says)| says)
}

/// The records of a list as the renderer writes it. The last one may have been cut short: then it is left out, and `whole` is false.
pub fn records(list: &[u8]) -> Result<(Vec<&[u8]>, bool), String> {
    let mut r = Reader(list.strip_prefix(RECORDS).ok_or("not a list of pipelines")?);
    let mut out = Vec::new();
    while !r.0.is_empty() {
        let Ok(record) = r.word().and_then(|n| r.take(n as usize)) else { return Ok((out, false)) };
        out.push(record);
    }
    Ok((out, true))
}

/// What a list gave.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Made {
    pub taken: usize,
    /// How many were left out, by why.
    pub left_out: BTreeMap<String, usize>,
}

/// The file of a release as the source keeps it: [`PACKED`], the length it unpacks to (u32, little endian) and a zlib stream.
pub fn packed(file: &[u8]) -> Result<Vec<u8>, String> {
    if file.len() > MOST {
        return Err(format!("a list of {} bytes, of {MOST} at most", file.len()));
    }
    let mut room = vec![0; zlib_rs::compress_bound(file.len())];
    let (stream, code) = zlib_rs::compress_slice(&mut room, file, zlib_rs::DeflateConfig::new(9));
    if code != zlib_rs::ReturnCode::Ok {
        return Err(format!("packing the list: {code:?}"));
    }
    Ok([&PACKED[..], &(file.len() as u32).to_le_bytes(), stream].concat())
}

/// What [`packed`] was given. [`open`] checks what is in it.
pub fn unpacked(packed: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = Reader(packed.strip_prefix(PACKED).ok_or("not a packed list of pipelines")?);
    let len = r.word()? as usize;
    if len > MOST {
        return Err(format!("a list of {len} bytes, of {MOST} at most"));
    }
    let mut out = vec![0; len];
    let (got, code) = zlib_rs::decompress_slice(&mut out, r.0, zlib_rs::InflateConfig::default());
    if code != zlib_rs::ReturnCode::Ok || got.len() != len {
        return Err("a damaged list".into());
    }
    Ok(out)
}

/// Whether this is the file of a release, not a list as the renderer writes it.
pub fn is_release(file: &[u8]) -> bool {
    file.starts_with(TAG)
}

/// Makes the file of a release from a list as the renderer writes it. `build`: the game's executable, by its BLAKE3 in hex.
pub fn make(list: &[u8], build: &str, version: u32) -> Result<(Vec<u8>, Made), String> {
    let build = blake3::Hash::from_hex(build).map_err(|e| e.to_string())?;
    let (mut body, mut made, mut seen) = (RECORDS.to_vec(), Made::default(), HashSet::new());
    for record in records(list)?.0 {
        match plain(record) {
            Ok(plain) => {
                let len = (plain.len() as u32).to_le_bytes();
                if !seen.contains(&plain) {
                    body.extend(len);
                    body.extend(&plain);
                    made.taken += 1;
                    seen.insert(plain);
                }
            }
            Err(why) => *made.left_out.entry(why).or_default() += 1,
        }
    }
    let mut file = TAG.to_vec();
    file.extend(build.as_bytes());
    file.extend(version.to_le_bytes());
    file.extend(blake3::hash(&body).as_bytes());
    file.extend(body);
    Ok((file, made))
}

/// The version and the list in the file of a release, if it is for this build of the game and holds nothing but what [`plain`] lets through.
pub fn open<'a>(file: &'a [u8], build: &str) -> Result<(u32, &'a [u8]), String> {
    let (head, body) = file.split_at_checked(HEAD).filter(|(head, _)| head.starts_with(TAG)).ok_or("not a release's list of pipelines")?;
    let part = |at: usize| <[u8; 32]>::try_from(&head[at..at + 32]).expect("thirty-two bytes");
    if blake3::Hash::from_bytes(part(8)).to_hex().as_str() != build {
        return Err("a list for another build of the game".into());
    }
    if blake3::hash(body).as_bytes() != &part(44) {
        return Err("a damaged list".into());
    }
    let (all, whole) = records(body)?;
    if !whole {
        return Err("a list that ends too early".into());
    }
    for (at, record) in all.iter().enumerate() {
        if plain(record).map_err(|why| format!("record {at}: {why}"))? != *record {
            return Err(format!("record {at}: something in its unused bytes"));
        }
    }
    Ok((u32::from_le_bytes(head[40..44].try_into().expect("four bytes")), body))
}

/// The hashes of the programs a record names. (None of one that is no record.)
fn programs(record: &[u8]) -> Option<Vec<u64>> {
    let mut r = Reader(record);
    (0..r.byte().ok()?).map(|_| {
        r.byte().ok()?;
        Some(u64::from_le_bytes(r.take(8).ok()?.try_into().ok()?))
    }).collect()
}

/// `list` without the records that name a program which is not in the file `containers`, and how many those were.
pub fn with_programs(list: &[u8], containers: &Path) -> Result<(Vec<u8>, usize), String> {
    let data = std::fs::read(containers).map_err(|e| format!("{}: {e}", containers.display()))?;
    let mut r = Reader(data.get(8..).unwrap_or_default());
    let mut have = HashSet::new();
    while let Ok(code) = r.word().and_then(|n| r.take(n as usize)) {
        have.insert(crate::pack::hash(code));
    }
    let (mut out, mut unknown) = (RECORDS.to_vec(), 0);
    for record in records(list)?.0 {
        if programs(record).is_some_and(|all| all.iter().all(|hash| have.contains(hash))) {
            out.extend((record.len() as u32).to_le_bytes());
            out.extend(record);
        } else {
            unknown += 1;
        }
    }
    Ok((out, unknown))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "0101010101010101010101010101010101010101010101010101010101010101";

    fn words(all: &[u32]) -> Vec<u8> {
        all.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    fn part(kind: u32, data: &[u8]) -> Vec<u8> {
        [&words(&[kind, data.len() as u32]), data].concat()
    }

    fn compute(hash: u64) -> Vec<u8> {
        [&[1, COMPUTE][..], &hash.to_le_bytes(), &[0]].concat()
    }

    fn drawn(parts: &[Vec<u8>]) -> Vec<u8> {
        [&[2, 0][..], &7u64.to_le_bytes(), &[1], &8u64.to_le_bytes(), &[1], &parts.concat()].concat()
    }

    fn input(name: &str) -> Vec<u8> {
        part(INPUTS, &[&words(&[1, name.len() as u32]), name.as_bytes(), &words(&[0, 6, 0, u32::MAX, 0, 0])].concat())
    }

    fn list(all: &[Vec<u8>]) -> Vec<u8> {
        all.iter().fold(RECORDS.to_vec(), |out, r| [&out[..], &(r.len() as u32).to_le_bytes(), r].concat())
    }

    /// Every setting with its numbers in range, and with `rubbish` in what is unused.
    fn everything(rubbish: u32) -> Vec<u8> {
        let parts = [8, 9, 10, 11, 13, 14, 15, 16, 17, 21].map(|kind| {
            let data: Vec<u32> = setting(kind).unwrap().1.into_iter().map(|w| match w {
                Unused => rubbish,
                Masks => 0x1234 | rubbish << 16,
                Colors => 15 | rubbish << 8,
                Float => 1.5f32.to_bits(),
                _ => 1,
            }).collect();
            part(kind, &words(&data))
        });
        drawn(&[&parts[..], &[input("TEXCOORD")]].concat())
    }

    #[test]
    fn hashes_and_settings_pass_and_unused_bytes_become_nought() {
        assert_eq!(plain(&compute(9)).unwrap(), compute(9));
        assert_eq!(plain(&everything(0)).unwrap(), everything(0));
        assert_eq!(plain(&everything(0xdead_beef)).unwrap(), everything(0));
        let says = describe(&everything(0)).unwrap();
        assert!(says.starts_with("vertex 0000000000000007; pixel 0000000000000008; ") && says.contains("vertex inputs TEXCOORD 0 6 0"), "{says}");
    }

    #[test]
    fn the_sizes_are_those_the_renderer_writes() {
        // (`part_of` in `created.rs`, without the type in front.)
        for (kind, bytes) in [(8, 332), (9, 4), (10, 44), (11, 52), (13, 4), (14, 4), (15, 36), (16, 4), (17, 12), (21, 60)] {
            assert_eq!(setting(kind).unwrap().1.len() * 4, bytes, "type {kind}");
        }
    }

    #[test]
    fn anything_else_in_a_record_is_refused() {
        let refused = |record: Vec<u8>| assert!(plain(&record).is_err());
        // A root signature, a program, a type nobody knows.
        for kind in [0, 1, 6, 18, 99] {
            refused(drawn(&[part(kind, b"RTS0 and more of")]));
        }
        refused(drawn(&[input("PedSkinWeight")]));
        refused(drawn(&[input("C:\\code\\shaders")]));
        refused(drawn(&[part(14, &words(&[4, 0x4443_4241]))]));
        refused(drawn(&[part(14, b"text")]));
        refused(drawn(&[part(14, &words(&[5]))]));
        for topology in [3, 19, 32] {
            assert!(plain(&drawn(&[part(14, &words(&[topology]))])).is_ok(), "{topology}");
        }
        refused(drawn(&[part(16, &words(&[28])), part(16, &words(&[28]))]));
        refused([compute(9), b"DXBC".to_vec()].concat());
        refused([&[1, 2][..], &7u64.to_le_bytes(), &[1]].concat());
        refused(vec![]);
        refused(everything(0)[..200].to_vec());
    }

    #[test]
    fn a_release_brings_what_passes_once_and_says_what_it_left_out() {
        let raw = list(&[compute(9), everything(1), everything(2), drawn(&[input("PedSkinWeight")])]);
        let (file, made) = make(&raw, BUILD, 3).unwrap();
        assert_eq!((made.taken, made.left_out.values().sum::<usize>()), (2, 1));
        let (version, body) = open(&file, BUILD).unwrap();
        assert_eq!((version, records(body).unwrap()), (3, (vec![&compute(9)[..], &everything(0)], true)));
    }

    #[test]
    fn a_list_with_anything_else_is_refused_even_if_its_sum_is_right() {
        let wrap = |body: &[u8]| [&TAG[..], &[1; 32], &1u32.to_le_bytes(), blake3::hash(body).as_bytes(), body].concat();
        assert!(open(&wrap(&list(&[compute(9)])), BUILD).is_ok());
        assert!(open(&wrap(&list(&[compute(9), everything(5)])), BUILD).unwrap_err().contains("record 1"), "rubbish in unused bytes");
        assert!(open(&wrap(&list(&[drawn(&[part(1, b"DXBC")])])), BUILD).is_err());
        assert!(open(&wrap(&[&list(&[compute(9)])[..], b"DXBC and more"].concat()), BUILD).is_err());
        let mut damaged = wrap(&list(&[compute(9)]));
        *damaged.last_mut().unwrap() ^= 1;
        assert!(open(&damaged, BUILD).unwrap_err().contains("damaged"));
        assert!(open(&wrap(&list(&[compute(9)])), &BUILD.replace('1', "2")).unwrap_err().contains("another build"));
        assert!(open(b"VICPSLS1", BUILD).is_err());
    }

    #[test]
    fn a_packed_list_comes_back_whole_or_not_at_all() {
        let (file, _) = make(&list(&[compute(9), everything(0)]), BUILD, 3).unwrap();
        let small = packed(&file).unwrap();
        assert_eq!(unpacked(&small).unwrap(), file);
        assert!(is_release(&file) && !is_release(&small));
        for wrong in [&small[..small.len() - 1], &small[..11], &file[..], &[]] {
            assert!(unpacked(wrong).is_err());
        }
        let mut longer = small.clone();
        longer[8] += 1;
        assert!(unpacked(&longer).is_err());
        longer[8..12].fill(0xff);
        assert!(unpacked(&longer).unwrap_err().contains("at most"));
        let mut damaged = small.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(unpacked(&damaged).is_err());
    }

    #[test]
    fn a_program_the_game_does_not_have_is_passed_over() {
        let path = std::env::temp_dir().join(format!("hustler-prepare-list-{}", std::process::id()));
        let code = b"a program";
        std::fs::write(&path, [&b"VICPSHD1"[..], &(code.len() as u32).to_le_bytes(), code].concat()).unwrap();
        let hash = crate::pack::hash(code);
        let (kept, unknown) = with_programs(&list(&[compute(hash), compute(9)]), &path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((kept, unknown), (list(&[compute(hash)]), 1));
    }
}
