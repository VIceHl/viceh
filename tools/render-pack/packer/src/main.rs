//! Local tool: a pack of finished programs out of the containers a run of the owner's game left in VODKA's cache.
//! packer <created-shaders.bin> <created-pipelines.bin> <replacements' .views folder> <compiled replacements folder> <out>
use larp_shader::emit::{self, HostShader};
use larp_shader::{HwStage, RootType};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

fn u32_at(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }
fn hash(b: &[u8]) -> u64 { u64::from_be_bytes(blake3::hash(b).as_bytes()[..8].try_into().unwrap()) }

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

fn elements(b: &[u8]) -> u32 {
    larp_shader::Container::parse(b).ok().and_then(|c| c.part(larp_shader::FourCC::OSG1).map(|p| u32_at(p.data, 0))).unwrap_or(0)
}

fn interface(folder: &str, h: u64) -> Option<String> { std::fs::read_to_string(format!("{folder}/{h:016x}.compute.interface")).ok() }

/// `larp-gpu`'s `shader_replace::without_translation`: the interface out of the console's layout and the replacement's file.
fn without_translation(container: &[u8], file: &str) -> Result<HostShader, String> {
    let c = larp_shader::Container::parse(container).map_err(|e| e.to_string())?;
    let native = larp_shader::native_programs(c.part(larp_shader::FourCC::DXIL).ok_or("no program")?.data).map_err(|e| e.to_string())?.into_iter().find(|p| p.stage == HwStage::Cs).ok_or("no compute program")?;
    if larp_shader::spill::is_spilled(&native) { return Err("spilled".into()) }
    let mut host = HostShader {
        stage: HwStage::Cs, dxil: vec![], user_data: vec![], samplers: vec![], static_samplers: vec![], root_cbvs: vec![], root_srvs: vec![], root_uavs: vec![],
        root_indexed_views: vec![], half_views: vec![], half_accesses: 0, lds_meetings: [0; 2], constant_reads: vec![], slot_views: vec![], promoted_cbvs: vec![],
        promoted_srvs: vec![], promoted_table_srvs: vec![], promoted_bundle: 0, promoted_samplers: vec![], promoted_table_uavs: vec![], raw_uav_shift_base: 0,
        packed_shifts: false, #[cfg(not(feature = "v092"))] direct_tables: false,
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

type Done = BTreeMap<(u64, u8, u8), (Vec<u8>, Vec<u8>)>;

fn main() {
    let arg: Vec<String> = std::env::args().skip(1).collect();
    emit::set_host_amd(true);
    emit::set_host_nvidia(false);
    emit::set_host_rdna2(false);
    emit::set_host_rx_9000(0x1002, 0x7590);
    emit::set_host_max_wave(64);
    emit::set_view_heap_limit(999_999);
    emit::set_view_title_limit(606_782);
    #[cfg(feature = "v092")]
    emit::set_translator_facts(emit::TranslatorFacts { join_edges: true, kill_exclusions: &[0xc5d4_ff74_b695_d1f2], ..Default::default() });
    let data = std::fs::read(&arg[0]).unwrap();
    let (mut at, mut all) = (8, HashMap::new());
    while at + 4 <= data.len() {
        let n = u32_at(&data, at) as usize;
        let Some(b) = data.get(at + 4..at + 4 + n) else { break };
        all.insert(hash(b), b);
        at += 4 + n;
    }
    let list = std::fs::read(&arg[1]).unwrap();
    let (mut at, mut stage_of, mut pairs) = (8, BTreeMap::new(), BTreeSet::new());
    while at + 4 <= list.len() {
        let n = u32_at(&list, at) as usize;
        let Some(r) = list.get(at + 4..at + 4 + n) else { break };
        let (mut mesh, mut pixel) = (None, None);
        for i in 0..r[0] as usize {
            let h = u64::from_le_bytes(r[2 + 9 * i..10 + 9 * i].try_into().unwrap());
            stage_of.insert(h, r[1 + 9 * i]);
            match r[1 + 9 * i] { 1 => pixel = Some(h), 7 => mesh = Some(h), _ => {} }
        }
        if let (Some(m), Some(p)) = (mesh, pixel) { pairs.insert((m, p)); }
        at += 4 + n;
    }
    println!("{} containers, {} programs named by pipelines, {} mesh and pixel pairs", all.len(), stage_of.len(), pairs.len());
    let views = |h: u64| -> Option<Vec<[u32; 3]>> {
        let text = std::fs::read_to_string(format!("{}/{h:016x}.compute.views", arg[2])).ok()?;
        Some(text.lines().filter_map(|l| {
            let l = l.split('#').next().unwrap().trim();
            let p: Vec<_> = l.split_whitespace().collect();
            (p.len() >= 3).then(|| [p[0].parse().unwrap(), p[1].parse().unwrap(), p[2].parse::<u32>().unwrap() << 1 | u32::from(p.len() > 3)])
        }).collect())
    };
    let compiled = |h: u64| std::fs::read(format!("{}/{h:016x}.compute.dxil", arg[3])).ok().or_else(|| std::fs::read(format!("{}/{h:016x}.compute.dxil", arg.get(5)?)).ok());
    let (done, failed) = (Mutex::new(Done::new()), Mutex::new(BTreeMap::<String, Vec<String>>::new()));
    let fail = |why: String, what: String| failed.lock().unwrap().entry(why).or_default().push(what);
    // (Stages of the pack: quad 0, vertex 1, pixel 2, compute 3, mesh 4.)
    let work: Vec<(u64, u8, bool)> = stage_of.iter().flat_map(|(&h, &s)| {
        let to = match s { 0 => 1, 1 => 2, 5 => 3, 7 => 4, _ => panic!() };
        [Some((h, to, false)), (to == 2).then_some((h, 0, true))].into_iter().flatten()
    }).collect();
    let next = AtomicUsize::new(0);
    let began = std::time::Instant::now();
    std::thread::scope(|s| for _ in 0..8 { std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || while let Some(&(h, stage, quad)) = work.get(next.fetch_add(1, Relaxed)) {
        let c = all[&h];
        let rays = views(h);
        // A program written by hand is written for the plain interface: every table by its word, and shifts out of t253 (VODKA's `replacement_abi`).
        let by_hand = rays.is_some() && compiled(h).is_some();
        let made = std::panic::catch_unwind(|| if by_hand { emit::with_promote_cbvs_disabled(|| emit::translate(c)) } else if quad { emit::translate_quad_masked(c) } else { emit::translate(c) });
        let mut host = match made {
            Ok(Ok(host)) => host,
            Ok(Err(_)) if interface(&arg[2], h).is_some() => match without_translation(c, &interface(&arg[2], h).unwrap()) {
                Ok(host) => host,
                Err(e) => { fail("no interface".into(), format!("{h:016x} {stage}: {e}")); continue }
            },
            Ok(Err(e)) => { fail(format!("does not translate{}", if rays.is_some() { " (traces rays)" } else { "" }), format!("{h:016x} {stage}: {e}")); continue }
            Err(_) => { fail("panics".into(), format!("{h:016x}")); continue }
        };
        let mut rows = Vec::new();
        if let Some(rays) = rays {
            let Some(code) = compiled(h) else {
                // The translator's own ray queries, where it has them for all of the program's walks.
                let of_views: Vec<_> = host.user_data.iter().filter_map(|u| match u.root { RootType::Other(k @ 0x105..=0x108) => Some([248 + k - 0x105, u.slot.into(), u.dword / 8, 0]), _ => None }).collect();
                if !of_views.is_empty() && !host.root_uavs.iter().any(|&u| u >= 248) && !host.root_srvs.contains(&254) {
                    host.user_data.retain(|u| !matches!(u.root, RootType::Other(0x105..=0x108)));
                    fail("(note) traces with the translator's own ray queries".into(), format!("{h:016x}"));
                    let code = std::mem::take(&mut host.dxil);
                    done.lock().unwrap().insert((h, stage, 0), (face(&host, &of_views), code));
                    continue;
                }
                fail("traces rays, no compiled replacement".into(), format!("{h:016x}")); continue };
            host.dxil = code;
            host.root_uavs.retain(|&u| u < 248);
            host.root_srvs.retain(|&t| !(248..252).contains(&t) && t != 254);
            host.user_data.retain(|u| !matches!(u.root, RootType::Other(0x100 | 0x105..=0x108)));
            for [k, slot, w] in rays {
                rows.push([248 + k, slot, (w >> 1) / 8, w & 1]);
                host.root_srvs.push(248 + k as u8);
                if w & 1 != 0 { host.root_uavs.push(248 + k as u8); if !host.root_uavs.contains(&254) { host.root_uavs.push(254) } }
            }
        }
        let code = std::mem::take(&mut host.dxil);
        done.lock().unwrap().insert((h, stage, 0), (face(&host, &rows), code));
    }).unwrap(); });
    println!("translated in {:.1?}", began.elapsed());
    // Pairs whose mesh program hands on more than its usual form does.
    let (mut joined, mut pixels) = (BTreeSet::new(), BTreeSet::new());
    let mut linked = Done::new();
    for &(m, p) in &pairs {
        let Some(usual) = done.lock().unwrap().get(&(m, 4, 0)).map(|d| d.1.clone()) else { continue };
        if elements(all[&m]) <= elements(&usual) { continue }
        joined.insert((m, p));
        let key = m ^ emit::link_key(all[&m], all[&p]).unwrap();
        if !linked.contains_key(&(key, 4, 2)) {
            match emit::link_mesh(all[&m], &usual, all[&p], false) {
                Ok(Some(h)) => { linked.insert((key, 4, 2), (vec![], h.dxil)); }
                Ok(None) => {}
                Err(e) => fail("a pair does not join".into(), format!("{m:016x} {p:016x}: {e}")),
            }
        }
        if pixels.insert(p) {
            for quad in [false, true] {
                match emit::link_pixel(all[&p], quad, false) {
                    Ok(h) => { linked.insert((p, if quad { 0 } else { 2 }, 2), (vec![], h.dxil)); }
                    Err(e) => fail("a pixel program does not join".into(), format!("{p:016x}: {e}")),
                }
            }
        }
    }
    let keys: Vec<String> = linked.keys().filter(|k| k.1 == 4).map(|k| format!("{:016x}", k.0)).collect();
    println!("{} pairs need a joined form: {} mesh forms, {} pixel programs", joined.len(), keys.len(), pixels.len());
    println!("KEYS {}", keys.join(" "));
    let mut done = done.into_inner().unwrap();
    done.extend(linked);
    for (why, what) in failed.into_inner().unwrap() { println!("{} {why}: {}", what.len(), what.iter().take(12).cloned().collect::<Vec<_>>().join("; ")) }
    let mut out = b"HUSTLER2".to_vec();
    out.extend((done.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    let mut at = (16 + 56 * done.len()) as u64;
    for ((h, s, f), (face, code)) in &done {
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
    std::fs::write(&arg[4], &out).unwrap();
    println!("{} programs, {} MB", done.len(), out.len() >> 20);
}
