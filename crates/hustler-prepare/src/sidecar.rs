// SPDX-License-Identifier: GPL-3.0-or-later
//! The tables a replacement program is written for: the `.views`, `.cbvs`, `.srvs`, `.tsrvs` and `.tuavs` files beside its DXIL,
//! applied to the translated program as `larp-gpu`'s `shader_replace::apply` applies them, so that code and bindings come from one source.
//! The file formats and the way they are applied follow vodka-continued's `crates/larp-gpu/src/shader_replace.rs` and
//! `shaders/replace/README.md` (GPL-3.0-or-later): https://git.gtahub.st/ClemEsBot1/vodka-continued/src/commit/97886f9d3d1d0547b69094976426f62dee378090/crates/larp-gpu/src/shader_replace.rs

use larp_shader::emit::sites::{self, RTAS_VIEWS, SLOT_INSTANCES, SLOT_POOL, SLOT_RT_COUNTS, SLOT_RTAS, USER_RTAS};
use larp_shader::emit::{self, HostShader, UserData};
use larp_shader::{Container, FourCC, RootType};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    pub views: Option<String>,
    pub cbvs: Option<String>,
    pub srvs: Option<String>,
    pub tsrvs: Option<String>,
    pub tuavs: Option<String>,
}

struct View {
    k: u8,
    slot: u8,
    dword: u32,
    positions: bool,
}

fn lines(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines().map(|l| l.split('#').next().unwrap_or_default().split_whitespace().collect::<Vec<_>>()).filter(|w| !w.is_empty())
}

fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("not a number: {word}"))
}

fn views(text: &str) -> Result<Vec<View>, String> {
    let mut out = Vec::new();
    for w in lines(text) {
        match w.as_slice() {
            ["heap"] => {}
            [k, slot, dword] | [k, slot, dword, "positions"] => {
                let k: u8 = number(k)?;
                if k >= RTAS_VIEWS {
                    return Err(format!("structure view {k}"));
                }
                out.push(View { k, slot: number(slot)?, dword: number(dword)?, positions: w.len() == 4 });
            }
            _ => return Err(format!("a views line: {w:?}")),
        }
    }
    Ok(out)
}

fn cbvs(text: &str) -> Result<Vec<(u8, u8, u32)>, String> {
    lines(text).map(|w| match w.as_slice() {
        [b, slot, entry] => Ok((number(b)?, number(slot)?, number(entry)?)),
        _ => Err(format!("a cbvs line: {w:?}")),
    }).collect()
}

/// Rows `(register, slot, entry, last)` and the `shift <dword>` line, if any.
type Shifted<T> = (Option<u32>, Vec<(u8, u8, u32, T)>);

fn shifted<T>(text: &str, last: impl Fn(&str) -> Result<T, String>) -> Result<Shifted<T>, String> {
    let (mut shift, mut out) = (None, Vec::new());
    for w in lines(text) {
        match w.as_slice() {
            ["shift", dword] => shift = Some(number(dword)?),
            [r, slot, entry, l] => out.push((number(r)?, number(slot)?, number(entry)?, last(l)?)),
            _ => return Err(format!("a table line: {w:?}")),
        }
    }
    Ok((shift, out))
}

fn shape(word: &str) -> Result<u8, String> {
    Ok(match word {
        "raw" => 11,
        "buf" => 10,
        "bufu" => 10 | 0x80,
        "tex1d" => 1,
        "tex1du" => 1 | 0x80,
        "tex2d" => 2,
        "tex2du" => 2 | 0x80,
        "tex3d" => 4,
        "tex3du" => 4 | 0x80,
        "texcube" => 5,
        "tex1darray" => 6,
        "tex2darray" => 7,
        "tex2darrayu" => 7 | 0x80,
        _ => return Err(format!("unknown shape {word}")),
    })
}

/// A resource the compiled code declares (`PSV0`).
struct Binding {
    kind: u32,
    space: u32,
    lower: u32,
    upper: u32,
    resource_kind: Option<u32>,
}

const KIND_STRUCTURE: u32 = 16;

fn bindings(code: &[u8]) -> Result<Vec<Binding>, String> {
    let c = Container::parse(code).map_err(|e| e.to_string())?;
    let psv = c.part(FourCC::PSV0).ok_or("no PSV0 part")?.data;
    let word = |at: usize| psv.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes"))).ok_or_else(|| "a PSV0 part cut short".to_owned());
    let info = word(0)? as usize;
    let count = word(4 + info)? as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    let stride = word(8 + info)? as usize;
    (0..count).map(|i| {
        let at = 12 + info + i * stride;
        Ok(Binding { kind: word(at)?, space: word(at + 4)?, lower: word(at + 8)?, upper: word(at + 12)?, resource_kind: if stride >= 24 { Some(word(at + 16)?) } else { None } })
    }).collect()
}

fn declared(host: &HostShader, b: &Binding, register: u32) -> bool {
    let root = |slots: &[u8]| b.space == emit::ROOT_CBV_SPACE && u8::try_from(register).is_ok_and(|r| slots.contains(&r));
    let table = |entries: &[(u8, u8, u32, u8)]| {
        b.space == emit::PROMOTED_TABLE_SRV_SPACE
            && u8::try_from(register).is_ok_and(|r| entries.iter().any(|&(tr, _, _, sh)| {
                tr == r && (b.kind == 4) == (sh & 0x7f == 11) && b.resource_kind.is_none_or(|k| k == u32::from(sh & 0x7f))
            }))
    };
    match b.kind {
        1 => b.space == emit::SAMPLER_SPACE && (register as usize) < host.static_samplers.len(),
        2 => (b.space == emit::USER_DATA_SPACE && register == 0 && host.user_data_dwords() > 0) || root(&host.root_cbvs),
        3 => table(&host.promoted_table_srvs),
        4 => (root(&host.root_srvs) && u8::try_from(register).is_ok_and(sites::is_rtas_slot) == (b.resource_kind == Some(KIND_STRUCTURE))) || table(&host.promoted_table_srvs),
        6 => table(&host.promoted_table_uavs),
        7 => root(&host.root_uavs),
        _ => false,
    }
}

fn add(list: &mut Vec<u8>, register: u8) {
    if !list.contains(&register) {
        list.push(register);
    }
}

/// Makes `host`, the translation of the program the replacement `code` stands for, the replacement: its tables in place of the
/// translation's, and its code. An error names what the code binds that the tables do not give.
pub(crate) fn apply(host: &mut HostShader, code: &[u8], files: &Files) -> Result<(), String> {
    let declared_views = files.views.as_deref().map(views).transpose()?.unwrap_or_default();
    // The structure rows come from the file, never from the translation alone: a view the translation walks that the file does not
    // declare would be a row whose code is not the replacement's.
    for u in &host.user_data {
        if let RootType::Other(k) = u.root
            && (USER_RTAS..USER_RTAS + u32::from(RTAS_VIEWS)).contains(&k)
            && !declared_views.iter().any(|v| u32::from(v.k) == k - USER_RTAS)
        {
            return Err(format!("structure view {} of the translation is not in the .views file", k - USER_RTAS));
        }
    }
    for v in declared_views {
        let root = RootType::Other(USER_RTAS + u32::from(v.k));
        if let Some(u) = host.user_data.iter().find(|u| u.root == root) {
            if (u.slot, u.dword) != (v.slot, v.dword) {
                return Err(format!("structure view {} at root parameter {} dword {}, the translation at {} dword {}", v.k, v.slot, v.dword, u.slot, u.dword));
            }
        } else {
            let index = host.user_data.iter().map(|u| u.index + 1).max().unwrap_or(0);
            host.user_data.push(UserData { index, slot: v.slot, root, dword: v.dword });
        }
        add(&mut host.root_srvs, SLOT_RTAS + v.k);
        if v.positions {
            for slot in [SLOT_INSTANCES + v.k, SLOT_POOL, SLOT_RT_COUNTS] {
                add(&mut host.root_uavs, slot);
            }
        }
    }
    // The translation's own promoted tables go; the replacement's files say what stands in their place.
    let had_abi_opt = !host.promoted_cbvs.is_empty() || !host.promoted_srvs.is_empty() || !host.promoted_table_srvs.is_empty() || host.packed_shifts;
    if !host.promoted_cbvs.is_empty() {
        host.root_cbvs.retain(|&s| s < emit::PROMOTED_CBV_BASE);
        add(&mut host.root_srvs, emit::SLOT_TABLES);
        host.promoted_cbvs.clear();
    }
    if !host.promoted_srvs.is_empty() || !host.promoted_table_srvs.is_empty() {
        host.root_srvs.retain(|&s| !(s >= emit::PROMOTED_SRV_BASE && s < SLOT_RTAS));
        host.user_data.retain(|u| u.root != RootType::Other(emit::USER_PROMOTED_SRV_SHIFTS));
        add(&mut host.root_srvs, emit::SLOT_TABLES);
        host.promoted_srvs.clear();
        host.promoted_table_srvs.clear();
    }
    host.promoted_bundle = 0;
    host.promoted_samplers.clear();
    host.promoted_table_uavs.clear();
    if had_abi_opt {
        host.packed_shifts = false;
        if host.root_srvs.contains(&emit::SLOT_TABLES) {
            add(&mut host.root_srvs, emit::SLOT_SHIFTS);
        }
    }
    let binds = bindings(code)?;
    for slot in [emit::SLOT_SHIFTS, emit::SLOT_TABLES] {
        if !binds.iter().any(|b| b.kind == 4 && b.space == emit::ROOT_CBV_SPACE && (b.lower..=b.upper).contains(&u32::from(slot))) {
            host.root_srvs.retain(|&s| s != slot);
        }
    }
    for (b, slot, entry) in files.cbvs.as_deref().map(cbvs).transpose()?.unwrap_or_default() {
        add(&mut host.root_cbvs, b);
        host.promoted_cbvs.push((b, slot, entry));
    }
    let (srv_shift, srvs) = files.srvs.as_deref().map(|t| shifted(t, number::<u32>)).transpose()?.unwrap_or_default();
    let (tsrv_shift, tsrvs) = files.tsrvs.as_deref().map(|t| shifted(t, shape)).transpose()?.unwrap_or_default();
    if !srvs.is_empty() || tsrvs.iter().any(|&(.., sh)| sh == 11) {
        let index = srv_shift.or(tsrv_shift).ok_or("raw table SRVs without a shift dword")?;
        if host.user_data.iter().any(|u| u.index == index) {
            return Err(format!("shift dword {index} is taken"));
        }
        host.user_data.push(UserData { index, slot: 0, root: RootType::Other(emit::USER_PROMOTED_SRV_SHIFTS), dword: 0 });
    }
    for &(t, ..) in &srvs {
        add(&mut host.root_srvs, t);
    }
    host.promoted_srvs.extend(srvs);
    host.promoted_table_srvs.extend(tsrvs);
    let (_, tuavs) = files.tuavs.as_deref().map(|t| shifted(t, shape)).transpose()?.unwrap_or_default();
    host.promoted_table_uavs.extend(tuavs);
    if let Some(b) = binds.iter().find(|b| b.upper < b.lower || b.upper - b.lower >= 256 || (b.lower..=b.upper).any(|r| !declared(host, b, r))) {
        return Err(format!("the code binds register {}..{} space {} (kind {}), which its tables do not give", b.lower, b.upper, b.space, b.kind));
    }
    // And the other way: every structure the tables give, the code reads.
    for &slot in host.root_srvs.iter().filter(|&&s| sites::is_rtas_slot(s)) {
        if !binds.iter().any(|b| b.kind == 4 && b.space == emit::ROOT_CBV_SPACE && (b.lower..=b.upper).contains(&u32::from(slot))) {
            return Err(format!("the tables give the structure t{slot}, which the code does not read"));
        }
    }
    host.dxil = code.to_vec();
    host.half_views.clear();
    host.half_accesses = 0;
    host.lds_meetings = [0; 2];
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_views_line_of_another_shape_is_refused() {
        assert_eq!(views("heap\n0 1 32 positions\n# a note\n1 2 40\n").unwrap().len(), 2);
        assert!(views("4 1 32\n").is_err());
        assert!(views("0 1\n").is_err());
        assert!(views("0 1 x\n").is_err());
    }
}
