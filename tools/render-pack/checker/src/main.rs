//! Local tool: does a pack read by the renderer's own reader, give root signatures, and make pipelines on this card?
//! checker <pack> <list> <how many graphics sets> <how many compute> [only rays]
#![allow(dead_code, unused, clippy::all)]
mod render {
    macro_rules! from { ($($n:ident $p:literal)*) => { $(#[path = $p] pub mod $n;)* } }
    from! { desc "../../../hus/crates/hustler-pc/src/render/desc.rs" plan "../../../hus/crates/hustler-pc/src/render/plan.rs"
        bindings "../../../hus/crates/hustler-pc/src/render/bindings.rs" rootsig "../../../hus/crates/hustler-pc/src/render/rootsig.rs"
        pack "../../../hus/crates/hustler-pc/src/render/pack.rs" values "../../../hus/crates/hustler-pc/src/render/values.rs"
        created "../../../hus/crates/hustler-pc/src/render/created.rs" formats "../../../hus/crates/hustler-pc/src/render/formats.rs" joined "../../../hus/crates/hustler-pc/src/render/joined.rs" }
}
use render::desc::*;
use render::*;
use std::collections::*;
use std::sync::Mutex;
use std::sync::atomic::*;
use std::time::Instant;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

#[derive(Default)]
struct Stream(Vec<u64>);
impl Stream {
    fn add<T: Copy>(&mut self, kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, v: T) {
        let a = align_of::<T>().max(4);
        let at = 4usize.next_multiple_of(a);
        let bytes = (at + size_of::<T>()).next_multiple_of(8);
        let from = self.0.len();
        self.0.resize(from + bytes / 8, 0);
        unsafe {
            let p = self.0.as_mut_ptr().add(from).cast::<u8>();
            p.cast::<i32>().write(kind.0);
            p.add(at).cast::<T>().write_unaligned(v);
        }
    }
}
fn code(c: &[u8]) -> D3D12_SHADER_BYTECODE { D3D12_SHADER_BYTECODE { pShaderBytecode: c.as_ptr().cast(), BytecodeLength: c.len() } }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AddVectoredExceptionHandler(first: u32, f: unsafe extern "system" fn(*mut [usize; 2]) -> i32) -> usize;
    fn GetModuleHandleExW(flags: u32, at: usize, out: *mut usize) -> i32;
    fn GetModuleFileNameW(m: usize, out: *mut u16, n: u32) -> u32;
    fn RtlCaptureStackBackTrace(skip: u32, n: u32, out: *mut usize, h: *mut u32) -> u16;
    fn ExitProcess(c: u32) -> !;
}
thread_local! { static NOW: std::cell::RefCell<String> = Default::default(); }
fn whose(at: usize) -> String {
    let (mut m, mut n) = (0, [0u16; 300]);
    unsafe { GetModuleHandleExW(6, at, &mut m); let l = GetModuleFileNameW(m, n.as_mut_ptr(), 300); format!("{}+{:#x}", String::from_utf16_lossy(&n[..l as usize]).rsplit(char::from(92)).next().unwrap(), at.wrapping_sub(m)) }
}
unsafe extern "system" fn fault(e: *mut [usize; 2]) -> i32 {
    unsafe {
        let r = (*e)[0] as *const u32;
        if *r != 0xc0000005 { return 0 }
        let at = *(r.cast::<usize>().add(2));
        let mut s = [0usize; 24];
        let n = RtlCaptureStackBackTrace(0, 24, s.as_mut_ptr(), std::ptr::null_mut());
        eprintln!("FAULT at {} during {} | {}", whose(at), NOW.with(|n| n.borrow().clone()), s[..n as usize].iter().map(|&a| whose(a)).collect::<Vec<_>>().join(" < "));
        ExitProcess(77)
    }
}

fn main() {
    unsafe { AddVectoredExceptionHandler(1, fault) };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pack = pack::Pack::open(a[0].as_ref()).unwrap();
    let (mut n, mut bad) = (BTreeMap::new(), BTreeMap::<String, Vec<u64>>::new());
    for (h, s) in pack.programs() {
        match pack.program(h, s) { Ok(_) => *n.entry(s).or_insert(0) += 1, Err(e) => bad.entry(e.split(": ").skip(1).collect::<Vec<_>>().join(": ")).or_default().push(h) }
    }
    println!("read: {n:?}");
    bad.iter().for_each(|(e, h)| println!("  refused {}: {e} {:016x?}", h.len(), &h[..h.len().min(4)]));
    let all = created::pipelines(a[1].as_ref()).unwrap();
    let mut sets = BTreeMap::new();
    for p in &all { sets.entry((p.compute, p.mesh, p.vertex, p.pixel)).or_insert(p); }
    println!("{} pipelines, {} sets of programs", all.len(), sets.len());
    let device = unsafe { let mut d: Option<ID3D12Device2> = None; D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut d).unwrap(); d.unwrap() };
    let mut why = BTreeMap::<String, Vec<String>>::new();
    let mut roots = HashSet::new();
    let mut ready = Vec::new();
    let (mut joined_ok, mut dwords) = (0, 0);
    for (_, p) in &sets {
        let (first, stage) = if let Some(h) = p.compute { (h, Stage::Compute) } else if let Some(h) = p.mesh { (h, Stage::Mesh) } else { (p.vertex.unwrap(), Stage::Vertex) };
        let name = format!("{stage:?} {first:016x} {:016x}", p.pixel.unwrap_or(0));
        let mut run = || -> Result<_, String> {
            let f = pack.program(first, stage).map_err(|e| format!("first program: {}", e.split(' ').filter(|w| w.len() != 16).collect::<Vec<_>>().join(" ")))?;
            let px = p.pixel.map(|h| pack.program(h, Stage::Pixel)).transpose().map_err(|e| "pixel program missing".to_string())?;
            let mut codes = (f.code.clone(), px.as_ref().map(|p| p.code.clone()));
            if let Some(px) = &px {
                let taken = values::taken(&px.code)?;
                if values::misfit(&values::handed_on(&f.code)?, &taken, stage == Stage::Mesh).is_some() {
                    let own = pack.joined(p.pixel.unwrap(), Stage::Pixel).ok_or("does not fit, no joined pixel program")?;
                    let taken = values::taken(&own)?;
                    let best = joined::forms(first).filter_map(|k| pack.joined(k, Stage::Mesh)).filter_map(|c| { let h = values::handed_on(&c).ok()?; values::misfit(&h, &taken, true).is_none().then_some((h.len(), c)) }).min_by_key(|x| x.0).ok_or("does not fit, no joined mesh program fits")?;
                    codes = (best.1, Some(own));
                    joined_ok += 1;
                }
            }
            let mut stages = vec![(stage, &*f.bindings)];
            if let Some(px) = &px { stages.push((Stage::Pixel, &*px.bindings)); }
            let sig = rootsig::build(&stages, p.graphics.as_ref().is_some_and(|g| !g.inputs.is_empty()))?;
            dwords = dwords.max(sig.plan.dwords);
            roots.insert(sig.bytes.clone());
            Ok((codes, sig.bytes, f.bindings.structures.len()))
        };
        match run() { Ok(r) => ready.push((name, *p, r)), Err(e) => why.entry(e).or_default().push(name) }
    }
    println!("{} sets fit and have a root signature, {joined_ok} of them by joined forms, {} different root signatures, at most {dwords} words", ready.len(), roots.len());
    why.iter().for_each(|(e, h)| println!("  {}: {e}: {:?}", h.len(), &h[..h.len().min(4)]));
    let (graphics, compute): (usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    let part = |v: Vec<usize>, n: usize| -> Vec<usize> { let n = n.min(v.len()); (0..n).map(|i| v[i * v.len() / n]).collect() };
    let of = |f: &dyn Fn(&(String, &Pipeline, ((pack::Code, Option<pack::Code>), Vec<u8>, usize))) -> bool| ready.iter().enumerate().filter(|(_, r)| f(r)).map(|x| x.0).collect::<Vec<_>>();
    let normal = |p: &Pipeline| p.graphics.as_ref().is_some_and(|g| (1..=4).contains(&g.topology));
    let mut todo = of(&|r| r.2.2 > 0);
    println!("{} sets trace rays", todo.len());
    if a.len() < 5 {
        todo.extend(part(of(&|r| r.1.compute.is_some() && r.2.2 == 0), compute));
        todo.extend(part(of(&|r| r.1.mesh.is_some() && normal(r.1)), graphics));
        todo.extend(part(of(&|r| r.1.vertex.is_some() && normal(r.1)), graphics / 4));
    }
    if let Ok(only) = std::env::var("ONLY") { todo = of(&|r| only.split(',').any(|o| r.0.contains(o))); println!("only {}", todo.len()); }
    let skip: HashSet<String> = std::env::var("SKIP").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default().lines().map(str::to_owned).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new((BTreeMap::<String, Vec<f64>>::new(), BTreeMap::<String, Vec<String>>::new())));
    let began = Instant::now();
    std::thread::scope(|s| for _ in 0..std::env::var("THREADS").map_or(6, |t| t.parse().unwrap()) { s.spawn(|| while let Some(&i) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
        let (name, p, ((first, pixel), root, rays)) = &ready[i];
        // (The glass prepass that VODKA leaves out on RDNA 4: it can stop the driver's compiler.)
        if name.contains("cad3ecfdcdcf2a7d") { continue }
        let kind = format!("{}{}", name.split(' ').next().unwrap(), if *rays > 0 { " with rays" } else { "" });
        if skip.contains(name) { continue }
        eprintln!("> {name}"); NOW.with(|n| *n.borrow_mut() = name.clone());
        let t = Instant::now();
        let made = unsafe { device.CreateRootSignature::<ID3D12RootSignature>(0, root) }.map_err(|e| format!("root signature: {e}")).and_then(|sig| {
            let mut st = Stream::default();
            st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, sig.as_raw());
            let is = if p.compute.is_some() { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS } else if p.mesh.is_some() { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS } else { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS };
            st.add(is, code(first));
            let mut elements = Vec::new();
            if let Some(g) = &p.graphics {
                if let Some(px) = pixel { st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, code(px)); }
                
                elements.extend(g.inputs.iter().map(|i| D3D12_INPUT_ELEMENT_DESC { SemanticName: windows::core::PCSTR(i.name.as_ptr()), SemanticIndex: i.index, Format: i.format, InputSlot: i.slot, AlignedByteOffset: i.offset, InputSlotClass: if i.per_instance { D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA } else { D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA }, InstanceDataStepRate: i.step }));
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, g.blend);
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK, g.sample_mask);
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, g.rasterizer);
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1, g.depth);
                if p.vertex.is_some() { st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT, D3D12_INPUT_LAYOUT_DESC { pInputElementDescs: elements.as_ptr(), NumElements: elements.len() as u32 }); st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_IB_STRIP_CUT_VALUE, g.strip_cut); }
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY, D3D12_PRIMITIVE_TOPOLOGY_TYPE(g.topology));
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, g.targets);
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT, formats::plain(g.depth_format));
                st.add(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC, g.samples);
            }
            let d = D3D12_PIPELINE_STATE_STREAM_DESC { SizeInBytes: st.0.len() * 8, pPipelineStateSubobjectStream: st.0.as_mut_ptr().cast() };
            unsafe { device.CreatePipelineState::<ID3D12PipelineState>(&d) }.map_err(|e| format!("pipeline: {e}"))
        });
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!("< {name}");
        let mut o = out.lock().unwrap();
        match made { Ok(_) => o.0.entry(kind).or_default().push(ms), Err(e) => o.1.entry(format!("{kind}: {e}")).or_default().push(format!("{name} {:?}", p.graphics.as_ref().map(|g| (g.targets.RTFormats, g.depth_format)))) }
    }); });
    let (made, not) = out.into_inner().unwrap();
    println!("pipelines on the card in {:.1?}", began.elapsed());
    for (k, mut v) in made { v.sort_by(f64::total_cmp); println!("  {k}: {} made, median {:.0} ms, mean {:.0}, longest {:.0}", v.len(), v[v.len() / 2], v.iter().sum::<f64>() / v.len() as f64, v[v.len() - 1]); }
    not.iter().for_each(|(k, v)| println!("  NOT {}: {k}: {:?}", v.len(), &v[..v.len().min(3)]));
    println!("device: {:?}", unsafe { device.GetDeviceRemovedReason() });
}
