//! Read-only exporter for FFXII Zodiac Age PC character model clusters
//! (`*.dae.phyre`, PhyreEngine "RYHP" D3D11) to glTF 2.0 (.glb).
//! Layout notes: analysis/formats/phyre-model.md. std only.
use std::fmt::Write as _;
use std::{env, fs, process};

fn u32at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}
fn f32at(d: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}

struct List {
    class: String,
    count: usize,
    obj_size: usize, // packed size of one object
    off: usize,      // start of objects
    arrays_off: usize,
    arrays_size: usize,
}

struct Block {
    stride: usize,
    elems: usize,
    streams: Vec<(u32, u8, u8, u8)>, // offset, renderDataType, type, set
    off: usize,
    size: usize,
}

struct Seg {
    material: u32,
    remap: Vec<(u16, u16)>,
    prim: u32,
    blocks: Vec<Block>,
    min_idx: u32,
    max_idx: u32,
    idx_count: usize,
    idx_type: u8,
    ib_off: usize,
    ib_size: usize,
}

struct Model {
    d: Vec<u8>,
    lists: Vec<List>,
    vb_start: usize,
    ib_start: usize,
    segs: Vec<Seg>,
    parents: Vec<i32>,
    node_names: Vec<String>, // indexed by sN
    skel_to_s: Vec<usize>,   // skeleton matrix i -> sN
    mats: Vec<[f32; 16]>,
    imports: Vec<String>,
}

fn cstrings(d: &[u8]) -> Vec<String> {
    d.split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

impl Model {
    fn list(&self, name: &str) -> Option<&List> {
        self.lists.iter().find(|l| l.class == name)
    }
}

fn parse(d: Vec<u8>) -> Result<Model, String> {
    if d.len() < 0x78 || &d[0..4] != b"RYHP" {
        return Err("not a PhyreEngine cluster".into());
    }
    if &d[12..16] != b"11XD" {
        return Err("not a D3D11 cluster".into());
    }
    let ns = u32at(&d, 8) as usize;
    let nlists = u32at(&d, 0x10) as usize;
    let total_data = u32at(&d, 0x38) as usize;
    let ib_size = u32at(&d, 0x48) as usize;
    let vb_size = u32at(&d, 0x4c) as usize;
    if u32at(&d, 0x54) != 0x01020304 {
        return Err("bad endian marker".into());
    }
    let nt = u32at(&d, 0x5c) as usize;
    let nc = u32at(&d, 0x60) as usize;
    let nm = u32at(&d, 0x64) as usize;
    let cbase = 0x74 + 4 * nt;
    let sbase = cbase + 36 * nc + 24 * nm;
    let sname = |o: u32| -> String {
        let s = sbase + o as usize;
        let e = d[s..].iter().position(|&b| b == 0).unwrap_or(0) + s;
        String::from_utf8_lossy(&d[s..e]).into_owned()
    };
    let class_names: Vec<String> = (0..nc).map(|i| sname(u32at(&d, cbase + 36 * i + 8))).collect();
    let hbase = 0x54 + ns;
    let mut p = hbase + 36 * nlists;
    let mut lists = Vec::new();
    for i in 0..nlists {
        let h = hbase + 36 * i;
        let cid = u32at(&d, h) as usize;
        let count = u32at(&d, h + 4) as usize;
        let size = u32at(&d, h + 8) as usize;
        let osz = u32at(&d, h + 12) as usize;
        let asz = u32at(&d, h + 16) as usize;
        lists.push(List {
            class: class_names.get(cid.wrapping_sub(1)).cloned().unwrap_or_default(),
            count,
            obj_size: if count > 0 { osz / count } else { 0 },
            off: p,
            arrays_off: p + osz,
            arrays_size: asz,
        });
        p += size;
    }
    if p - (hbase + 36 * nlists) != total_data {
        return Err(format!("list sizes {} != totalDataSize {}", p - (hbase + 36 * nlists), total_data));
    }
    if ib_size + vb_size > d.len() {
        return Err("buffer sizes exceed file".into());
    }
    let ib_start = d.len() - ib_size - vb_size;
    let vb_start = d.len() - vb_size;
    let mut m = Model {
        d,
        lists,
        vb_start,
        ib_start,
        segs: vec![],
        parents: vec![],
        node_names: vec![],
        skel_to_s: vec![],
        mats: vec![],
        imports: vec![],
    };
    // sequential consumption of segments -> data blocks -> vertex streams, skin remaps
    let seg_l = m.list("PMeshSegment").ok_or("no PMeshSegment")?;
    let (so, sc, ss) = (seg_l.off, seg_l.count, seg_l.obj_size);
    if ss != 61 {
        return Err(format!("unexpected PMeshSegment size {ss}"));
    }
    let db = m.list("PDataBlock").ok_or("no PDataBlock")?;
    let (dbo, dbs) = (db.off, db.obj_size);
    let vs = m.list("PVertexStream").ok_or("no PVertexStream")?;
    let (vso, vss) = (vs.off, vs.obj_size);
    let (sko, sks) = m.list("PSkinBoneRemap").map(|l| (l.off, l.obj_size)).unwrap_or((0, 4));
    let (mut bi, mut vi, mut ki) = (0usize, 0usize, 0usize);
    let mut segs = Vec::new();
    for s in 0..sc {
        let o = so + s * ss;
        let d = &m.d;
        let nskin = u32at(d, o + 8) as usize;
        let nblk = u32at(d, o + 29) as usize;
        let mut remap = Vec::new();
        for _ in 0..nskin {
            let r = sko + ki * sks;
            remap.push((u16::from_le_bytes([d[r], d[r + 1]]), u16::from_le_bytes([d[r + 2], d[r + 3]])));
            ki += 1;
        }
        let mut blocks = Vec::new();
        for _ in 0..nblk {
            let b = dbo + bi * dbs;
            bi += 1;
            let nstreams = u32at(d, b + 8) as usize;
            let mut streams = Vec::new();
            for _ in 0..nstreams {
                let v = vso + vi * vss;
                vi += 1;
                streams.push((u32at(d, v), d[v + 4], d[v + 5], d[v + 6]));
            }
            blocks.push(Block {
                stride: u32at(d, b) as usize,
                elems: u32at(d, b + 4) as usize,
                streams,
                off: u32at(d, b + 19) as usize,
                size: u32at(d, b + 23) as usize,
            });
        }
        let ix = o + 34;
        segs.push(Seg {
            material: u32at(d, o),
            remap,
            prim: u32at(d, o + 13),
            blocks,
            min_idx: u32at(d, ix),
            max_idx: u32at(d, ix + 4),
            idx_count: u32at(d, ix + 8) as usize,
            idx_type: d[ix + 12],
            ib_off: u32at(d, ix + 19) as usize,
            ib_size: u32at(d, ix + 23) as usize,
        });
    }
    m.segs = segs;
    if let Some(l) = m.list("PMesh") {
        let (o, ao) = (l.off, l.arrays_off);
        let npar = u32at(&m.d, o + 25) as usize;
        // The 34-int array in PMesh's arrays area is matrixParents (+1 trailing entry).
        let v: Vec<i32> = (0..=npar).map(|i| u32at(&m.d, ao + 4 * i) as i32).collect();
        m.parents = v;
    }
    if let Some(l) = m.list("PSkeletonJointBounds") {
        let (o, sz, n) = (l.off, l.obj_size, l.count);
        m.skel_to_s = (0..n).map(|i| u32at(&m.d, o + sz * i + 12) as usize).collect();
    }
    if let Some(l) = m.list("PMatrix4") {
        let (o, n) = (l.off, l.count);
        m.mats = (0..n)
            .map(|i| core::array::from_fn(|k| f32at(&m.d, o + 64 * i + 4 * k)))
            .collect();
    }
    if let Some(l) = m.list("PNode") {
        let (o, sz, cnt, ao, asz) = (l.off, l.obj_size, l.count, l.arrays_off, l.arrays_size);
        let strs: Vec<String> = m.d[ao..ao + asz].split(|&b| b == 0).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
        let npar = m.parents.len().saturating_sub(1);
        let pb = m.skel_to_s.len();
        let mut names = vec![String::new(); npar];
        let close = |a: &[f32; 16], b: &[f32; 16]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        for i in 0..cnt.min(strs.len()) {
            if !strs[i].starts_with('s') || m.mats.len() < pb + npar {
                continue;
            }
            let mat: [f32; 16] = core::array::from_fn(|k| f32at(&m.d, o + sz * i + 4 + 4 * k));
            let pref: Option<usize> = strs[i][1..].split('_').next().and_then(|x| x.parse().ok());
            let mut best = None;
            for k in 0..npar {
                if names[k].is_empty() && close(&mat, &m.mats[pb + k]) && (best.is_none() || Some(k) == pref) {
                    best = Some(k);
                }
            }
            if let Some(k) = best {
                names[k] = strs[i].clone();
            }
        }
        m.node_names = names;
    }
    if let Some(l) = m.list("PAssetReferenceImport") {
        m.imports = cstrings(&m.d[l.arrays_off..l.arrays_off + l.arrays_size]);
    }
    Ok(m)
}

// ---------- vertex decode ----------
#[derive(Default)]
struct Verts {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    tan: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    wgt: Vec<[f32; 4]>,
    jnt: Vec<[u16; 4]>,
    col: Vec<[u8; 4]>,
}

fn decode(m: &Model, s: &Seg) -> Result<Verts, String> {
    let mut v = Verts::default();
    let (mut f12, mut f16) = (0, 0);
    for b in &s.blocks {
        if m.vb_start + b.off + b.size > m.d.len() || b.stride == 0 || b.size != b.stride * b.elems {
            return Err(format!("bad block off {} size {} stride {} n {}", b.off, b.size, b.stride, b.elems));
        }
        let base = m.vb_start + b.off;
        let d = &m.d;
        match b.stride {
            12 => {
                let t: Vec<[f32; 3]> = (0..b.elems)
                    .map(|i| core::array::from_fn(|k| f32at(d, base + i * 12 + 4 * k)))
                    .collect();
                match f12 {
                    0 => v.pos = t,
                    1 => v.nrm = t,
                    2 => v.tan = t,
                    _ => {}
                }
                f12 += 1;
            }
            // Only per-vertex UV blocks: a later block with another count must not replace them.
            8 if v.pos.is_empty() || b.elems == v.pos.len() => v.uv = (0..b.elems).map(|i| core::array::from_fn(|k| f32at(d, base + i * 8 + 4 * k))).collect(),
            16 => {
                if f16 == 1 {
                    v.wgt = (0..b.elems).map(|i| core::array::from_fn(|k| f32at(d, base + i * 16 + 4 * k))).collect();
                } else {
                    v.col = (0..b.elems).map(|i| core::array::from_fn(|k| (f32at(d, base + i * 16 + 4 * k).clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
                }
                f16 += 1;
            }
            4 => v.jnt = (0..b.elems).map(|i| core::array::from_fn(|k| d[base + i * 4 + k] as u16)).collect(),
            _ => {}
        }
    }
    Ok(v)
}

fn indices(m: &Model, s: &Seg) -> Result<Vec<u16>, String> {
    if s.idx_type != 12 || s.ib_size != s.idx_count * 2 || m.ib_start + s.ib_off + s.ib_size > m.vb_start {
        return Err(format!("bad index block type {} count {} size {}", s.idx_type, s.idx_count, s.ib_size));
    }
    let o = m.ib_start + s.ib_off;
    Ok((0..s.idx_count).map(|i| u16::from_le_bytes([m.d[o + 2 * i], m.d[o + 2 * i + 1]])).collect())
}

fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut r = [0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            for k in 0..4 {
                r[i * 4 + j] += a[i * 4 + k] * b[k * 4 + j];
            }
        }
    }
    r
}

/// Max |world(sN) * matrix[i] - I| over skeleton matrices, with world from the local chain
/// (row-vector convention: world = local * parentWorld). Near 0 means matrices 0..29 are inverse binds.
fn skel_check(m: &Model) -> f32 {
    let n = m.parents.len().saturating_sub(1);
    if m.mats.len() < m.skel_to_s.len() + n || m.skel_to_s.is_empty() {
        return f32::NAN;
    }
    let world = |mut s: usize| -> [f32; 16] {
        let mut w = m.mats[m.skel_to_s.len() + s];
        let mut guard = 0;
        while m.parents[s] >= 0 && guard < 64 {
            s = m.parents[s] as usize;
            w = mul(&w, &m.mats[m.skel_to_s.len() + s]);
            guard += 1;
        }
        w
    };
    let mut worst = 0f32;
    for (i, &s) in m.skel_to_s.iter().enumerate() {
        if s >= n {
            return f32::NAN;
        }
        let r = mul(&world(s), &m.mats[i]);
        for k in 0..16 {
            let e = if k % 5 == 0 { 1.0 } else { 0.0 };
            worst = worst.max((r[k] - e).abs());
        }
    }
    worst
}

fn info(m: &Model, path: &str) {
    println!("file {} ({} bytes)", path, m.d.len());
    println!(
        "buffers: IB at 0x{:x} ({} B), VB at 0x{:x} ({} B)",
        m.ib_start,
        m.vb_start - m.ib_start,
        m.vb_start,
        m.d.len() - m.vb_start
    );
    println!("instance lists:");
    for l in &m.lists {
        println!("  {:<34} x{:<4} packed {:>5} B", l.class, l.count, l.obj_size);
    }
    println!(
        "skeleton: {} names, {} parents, {} skeleton matrices, {} PMatrix4",
        m.node_names.len(),
        m.parents.len(),
        m.skel_to_s.len(),
        m.mats.len()
    );
    println!("  skeleton chain check (max |world*invbind - I|): {}", skel_check(m));
    println!("  skeleton matrix -> sN: {:?}", m.skel_to_s);
    for (i, n) in m.node_names.iter().enumerate() {
        println!("  node {i:>2} {:<18} parent {}", n, m.parents.get(i).copied().unwrap_or(-9));
    }
    println!("imports:");
    for s in &m.imports {
        println!("  {s}");
    }
    let (mut tv, mut ti) = (0, 0);
    for (i, s) in m.segs.iter().enumerate() {
        let sig: Vec<String> = s
            .blocks
            .iter()
            .map(|b| format!("{}x{}[{}]", b.stride, b.elems, b.streams.iter().map(|t| format!("{}", t.2)).collect::<Vec<_>>().join("/")))
            .collect();
        match (decode(m, s), indices(m, s)) {
            (Ok(v), Ok(ix)) => {
                let n = v.pos.len();
                let maxi = ix.iter().copied().max().unwrap_or(0) as usize;
                let nan = v.pos.iter().chain(v.nrm.iter()).flatten().any(|f| !f.is_finite())
                    || v.uv.iter().flatten().any(|f| !f.is_finite());
                let (mut umin, mut umax, mut vmin, mut vmax) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                for t in &v.uv {
                    umin = umin.min(t[0]);
                    umax = umax.max(t[0]);
                    vmin = vmin.min(t[1]);
                    vmax = vmax.max(t[1]);
                }
                let jmax = v.jnt.iter().flatten().copied().max().unwrap_or(0);
                let ws = v
                    .wgt
                    .iter()
                    .map(|w| w.iter().sum::<f32>())
                    .fold((f32::MAX, f32::MIN), |a, x| (a.0.min(x), a.1.max(x)));
                println!(
                    "seg {i:>2} mat {} prim {} verts {n} idx {} (max {maxi}, hdr {}..{}) remap {} {:?} jmax {jmax} wsum {:.2}..{:.2} uv [{umin:.2},{umax:.2}]x[{vmin:.2},{vmax:.2}] nan {nan} blocks {}",
                    s.material,
                    s.prim,
                    ix.len(),
                    s.min_idx,
                    s.max_idx,
                    s.remap.len(),
                    s.remap.iter().take(4).collect::<Vec<_>>(),
                    ws.0,
                    ws.1,
                    sig.join(",")
                );
                tv += n;
                ti += ix.len();
            }
            (a, b) => println!("seg {i} error: {:?} {:?}", a.err(), b.err()),
        }
    }
    println!("total vertices {tv}, indices {ti} ({} triangles)", ti / 3);
}

// ---------- glb ----------
struct Buf {
    bin: Vec<u8>,
    views: Vec<String>,
    accs: Vec<String>,
}
impl Buf {
    fn view(&mut self, data: &[u8], target: u32) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let off = self.bin.len();
        self.bin.extend_from_slice(data);
        let t = if target > 0 { format!(",\"target\":{target}") } else { String::new() };
        self.views.push(format!("{{\"buffer\":0,\"byteOffset\":{off},\"byteLength\":{}{t}}}", data.len()));
        self.views.len() - 1
    }
    fn acc(&mut self, view: usize, ctype: u32, n: usize, ty: &str, norm: bool, mm: Option<([f32; 3], [f32; 3])>) -> usize {
        let mut s = format!("{{\"bufferView\":{view},\"componentType\":{ctype},\"count\":{n},\"type\":\"{ty}\"");
        if norm {
            s.push_str(",\"normalized\":true");
        }
        if let Some((a, b)) = mm {
            write!(s, ",\"min\":[{},{},{}],\"max\":[{},{},{}]", a[0], a[1], a[2], b[0], b[1], b[2]).unwrap();
        }
        s.push('}');
        self.accs.push(s);
        self.accs.len() - 1
    }
}
fn fb(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}
fn jesc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
fn fl(f: f32) -> String {
    if f.is_finite() {
        format!("{f}")
    } else {
        "0".into()
    }
}

fn export(m: &Model, out: &str, base: &str) -> Result<(), String> {
    let mut b = Buf { bin: vec![], views: vec![], accs: vec![] };
    let mut prims = Vec::new();
    let mut mats = Vec::new();
    let tex: Vec<String> = m.imports.iter().filter(|s| s.ends_with(".dds")).map(|s| format!("\"{}\"", jesc(s))).collect();
    let tex = tex.join(",");
    for (i, s) in m.segs.iter().enumerate() {
        let v = decode(m, s)?;
        let ix = indices(m, s)?;
        let n = v.pos.len();
        if n == 0 || ix.iter().any(|&x| x as usize >= n) {
            return Err(format!("segment {i}: empty or index out of range"));
        }
        let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &v.pos {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        let mut at = String::new();
        let vw = b.view(&fb(&v.pos.concat()), 34962);
        let a = b.acc(vw, 5126, n, "VEC3", false, Some((mn, mx)));
        write!(at, "\"POSITION\":{a}").unwrap();
        if v.nrm.len() == n {
            let vw = b.view(&fb(&v.nrm.concat()), 34962);
            let a = b.acc(vw, 5126, n, "VEC3", false, None);
            write!(at, ",\"NORMAL\":{a}").unwrap();
        }
        if v.uv.len() == n {
            let vw = b.view(&fb(&v.uv.concat()), 34962);
            let a = b.acc(vw, 5126, n, "VEC2", false, None);
            write!(at, ",\"TEXCOORD_0\":{a}").unwrap();
        }
        if v.tan.len() == n && v.nrm.len() == n {
            let t: Vec<f32> = v.tan.iter().flat_map(|t| [t[0], t[1], t[2], 1.0]).collect();
            let vw = b.view(&fb(&t), 34962);
            let a = b.acc(vw, 5126, n, "VEC4", false, None);
            write!(at, ",\"TANGENT\":{a}").unwrap();
        }
        if v.col.len() == n {
            let vw = b.view(&v.col.concat(), 34962);
            let a = b.acc(vw, 5121, n, "VEC4", true, None);
            write!(at, ",\"COLOR_0\":{a}").unwrap();
        }
        if v.jnt.len() == n && v.wgt.len() == n {
            let mut jd: Vec<u8> = Vec::new();
            let mut wd: Vec<f32> = Vec::new();
            for k in 0..n {
                let mut w = v.wgt[k];
                let mut j = [0u16; 4];
                for c in 0..4 {
                    j[c] = s.remap.get(v.jnt[k][c] as usize).map(|r| r.1).unwrap_or(0);
                    if w[c] <= 0.0 {
                        j[c] = 0;
                        w[c] = 0.0;
                    }
                }
                let sum: f32 = w.iter().sum();
                if sum > 0.0 {
                    for x in w.iter_mut() {
                        *x /= sum;
                    }
                } else {
                    w[0] = 1.0;
                }
                for x in j {
                    jd.extend_from_slice(&x.to_le_bytes());
                }
                wd.extend_from_slice(&w);
            }
            let vw = b.view(&jd, 34962);
            let a = b.acc(vw, 5123, n, "VEC4", false, None);
            write!(at, ",\"JOINTS_0\":{a}").unwrap();
            let vw = b.view(&fb(&wd), 34962);
            let a = b.acc(vw, 5126, n, "VEC4", false, None);
            write!(at, ",\"WEIGHTS_0\":{a}").unwrap();
        }
        let idata: Vec<u8> = ix.iter().flat_map(|x| x.to_le_bytes()).collect();
        let vw = b.view(&idata, 34963);
        let ia = b.acc(vw, 5123, ix.len(), "SCALAR", false, None);
        prims.push(format!("{{\"attributes\":{{{at}}},\"indices\":{ia},\"material\":{i},\"mode\":4}}"));
        mats.push(format!(
            "{{\"name\":\"{base}_seg{i}_mat{}\",\"doubleSided\":true,\"pbrMetallicRoughness\":{{\"metallicFactor\":0,\"roughnessFactor\":1}},\"extras\":{{\"materialIndex\":{},\"modelTextures\":[{tex}]}}}}",
            s.material, s.material
        ));
    }
    // nodes 0..npar-1 are the sN skeleton nodes; the mesh node follows.
    let npar = m.parents.len().saturating_sub(1);
    let have_skin = npar > 0 && !m.skel_to_s.is_empty() && m.mats.len() >= m.skel_to_s.len() + npar && m.skel_to_s.iter().all(|&s| s < npar);
    let mut nodes: Vec<String> = Vec::new();
    let mut skin = String::new();
    let mut roots: Vec<usize> = Vec::new();
    if have_skin {
        let mut children: Vec<Vec<usize>> = vec![vec![]; npar];
        for k in 0..npar {
            let p = m.parents[k];
            if p >= 0 && (p as usize) < npar {
                children[p as usize].push(k);
            } else {
                roots.push(k);
            }
        }
        for k in 0..npar {
            let name = m.node_names.get(k).filter(|s| !s.is_empty()).cloned().unwrap_or(format!("s{k}"));
            let mt: Vec<String> = m.mats[m.skel_to_s.len() + k].iter().map(|&f| fl(f)).collect();
            let mut s = format!("{{\"name\":\"{}\",\"matrix\":[{}]", jesc(&name), mt.join(","));
            if !children[k].is_empty() {
                let c: Vec<String> = children[k].iter().map(|c| c.to_string()).collect();
                write!(s, ",\"children\":[{}]", c.join(",")).unwrap();
            }
            s.push('}');
            nodes.push(s);
        }
        let ibm: Vec<f32> = m.mats[..m.skel_to_s.len()].iter().flatten().copied().collect();
        let vw = b.view(&fb(&ibm), 0);
        let a = b.acc(vw, 5126, m.skel_to_s.len(), "MAT4", false, None);
        let j: Vec<String> = m.skel_to_s.iter().map(|s| s.to_string()).collect();
        skin = format!(
            "\"skins\":[{{\"name\":\"{base}_skin\",\"inverseBindMatrices\":{a},\"joints\":[{}],\"skeleton\":{}}}],",
            j.join(","),
            roots[0]
        );
        nodes.push(format!("{{\"name\":\"{base}\",\"mesh\":0,\"skin\":0}}"));
    } else {
        nodes.push(format!("{{\"name\":\"{base}\",\"mesh\":0}}"));
    }
    let mesh_node = nodes.len() - 1;
    let mut scene: Vec<String> = roots.iter().map(|r| r.to_string()).collect();
    scene.push(mesh_node.to_string());
    let json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"phyre-model\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[{}]}}],\"nodes\":[{}],{skin}\"meshes\":[{{\"name\":\"{base}\",\"primitives\":[{}]}}],\"materials\":[{}],\"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{{\"byteLength\":{}}}]}}",
        scene.join(","),
        nodes.join(","),
        prims.join(","),
        mats.join(","),
        b.accs.join(","),
        b.views.join(","),
        (b.bin.len() + 3) & !3
    );
    let mut jb = json.into_bytes();
    while jb.len() % 4 != 0 {
        jb.push(b' ');
    }
    while b.bin.len() % 4 != 0 {
        b.bin.push(0);
    }
    let total = 12 + 8 + jb.len() + 8 + b.bin.len();
    let mut o = Vec::with_capacity(total);
    o.extend_from_slice(b"glTF");
    o.extend_from_slice(&2u32.to_le_bytes());
    o.extend_from_slice(&(total as u32).to_le_bytes());
    o.extend_from_slice(&(jb.len() as u32).to_le_bytes());
    o.extend_from_slice(b"JSON");
    o.extend_from_slice(&jb);
    o.extend_from_slice(&(b.bin.len() as u32).to_le_bytes());
    o.extend_from_slice(b"BIN\0");
    o.extend_from_slice(&b.bin);
    fs::write(out, o).map_err(|e| e.to_string())
}

fn main() {
    let a: Vec<String> = env::args().collect();
    let usage = || -> ! {
        eprintln!("usage: phyre-model info <file.dae.phyre>\n       phyre-model export <file.dae.phyre> <out.glb>\n       phyre-model import <orig.dae.phyre> <edited.glb> <out.dae.phyre>");
        process::exit(2)
    };
    if a.len() < 3 {
        usage();
    }
    if a[1] == "mutate" && a.len() >= 5 {
        if let Err(e) = mutate(&a[2], &a[3], &a[4]) {
            eprintln!("{e}");
            process::exit(1);
        }
        return;
    }
    let d = fs::read(&a[2]).unwrap_or_else(|e| {
        eprintln!("read {}: {e}", a[2]);
        process::exit(1)
    });
    let m = parse(d).unwrap_or_else(|e| {
        eprintln!("parse error: {e}");
        process::exit(1)
    });
    match a[1].as_str() {
        "info" => { info(&m, &a[2]); if env::var("DUMP_JB").is_ok() { dump_jb(&m); dump_w(&m); dump_mesh(&m); dump_node(&m) } }
        "export" if a.len() >= 4 => {
            let base = std::path::Path::new(&a[2])
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("model")
                .split('.')
                .next()
                .unwrap_or("model")
                .to_string();
            if let Err(e) = export(&m, &a[3], &base) {
                eprintln!("export error: {e}");
                process::exit(1);
            }
            println!("wrote {}", a[3]);
        }
        "import" if a.len() >= 5 => {
            let glb = fs::read(&a[3]).unwrap_or_else(|e| {
                eprintln!("read {}: {e}", a[3]);
                process::exit(1)
            });
            match import(&m, &glb) {
                Ok((out, r)) => {
                    fs::write(&a[4], &out).unwrap_or_else(|e| {
                        eprintln!("write {}: {e}", a[4]);
                        process::exit(1)
                    });
                    println!("wrote {} ({} bytes; {} vertices kept as in the original, {} changed, {} segments resized)", a[4], out.len(), r.kept_verts, r.changed_verts, r.segs_resized);
                }
                Err(e) => {
                    eprintln!("import error: {e}");
                    process::exit(1);
                }
            }
        }
        _ => usage(),
    }
}

// ---------- import (write an edited glb back into the original cluster) ----------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Pos,
    Nrm,
    Uv,
    Tan,
    Bin,
    Col,
    Wgt,
    Jnt,
    Other,
}

fn roles(s: &Seg) -> Vec<Role> {
    let (mut f12, mut f16) = (0, 0);
    s.blocks
        .iter()
        .map(|b| match b.stride {
            12 => {
                f12 += 1;
                [Role::Pos, Role::Nrm, Role::Tan, Role::Bin].get(f12 - 1).copied().unwrap_or(Role::Other)
            }
            8 => Role::Uv,
            16 => {
                f16 += 1;
                [Role::Col, Role::Wgt].get(f16 - 1).copied().unwrap_or(Role::Other)
            }
            4 => Role::Jnt,
            _ => Role::Other,
        })
        .collect()
}

struct Glb {
    json: serde_json::Value,
    bin: Vec<u8>,
}

fn read_glb(d: &[u8]) -> Result<Glb, String> {
    if d.len() < 20 || &d[0..4] != b"glTF" {
        return Err("not a .glb file".into());
    }
    let mut p = 12;
    let (mut json, mut bin) = (None, vec![]);
    while p + 8 <= d.len() {
        let len = u32at(d, p) as usize;
        let ty = &d[p + 4..p + 8];
        let body = d.get(p + 8..p + 8 + len).ok_or("truncated glb chunk")?;
        if ty == b"JSON" {
            json = Some(serde_json::from_slice(body).map_err(|e| format!("glb json: {e}"))?);
        } else if ty == b"BIN\0" {
            bin = body.to_vec();
        }
        p += 8 + ((len + 3) & !3);
    }
    Ok(Glb { json: json.ok_or("glb has no JSON chunk")?, bin })
}

impl Glb {
    /// Accessor data as f32 components (n x comps), applying normalization for integer types.
    fn acc_f32(&self, idx: usize) -> Result<(Vec<f32>, usize, usize), String> {
        let a = &self.json["accessors"][idx];
        let n = a["count"].as_u64().ok_or("accessor count")? as usize;
        let comps = match a["type"].as_str().unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            t => return Err(format!("accessor type {t}")),
        };
        let ct = a["componentType"].as_u64().ok_or("componentType")?;
        let norm = a["normalized"].as_bool().unwrap_or(false);
        let csize = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(format!("componentType {ct}")),
        };
        let bv = &self.json["bufferViews"][a["bufferView"].as_u64().ok_or("accessor without bufferView")? as usize];
        let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = bv["byteStride"].as_u64().map(|s| s as usize).unwrap_or(csize * comps);
        let mut out = Vec::with_capacity(n * comps);
        for i in 0..n {
            for c in 0..comps {
                let o = off + i * stride + c * csize;
                let b = self.bin.get(o..o + csize).ok_or("accessor beyond buffer")?;
                let v = match ct {
                    5126 => f32::from_le_bytes(b.try_into().unwrap()),
                    5121 => {
                        if norm { b[0] as f32 / 255.0 } else { b[0] as f32 }
                    }
                    5123 => {
                        let x = u16::from_le_bytes(b.try_into().unwrap());
                        if norm { x as f32 / 65535.0 } else { x as f32 }
                    }
                    5125 => u32::from_le_bytes(b.try_into().unwrap()) as f32,
                    5120 => b[0] as i8 as f32,
                    _ => i16::from_le_bytes(b.try_into().unwrap()) as f32,
                };
                out.push(v);
            }
        }
        Ok((out, n, comps))
    }
    fn indices(&self, idx: usize) -> Result<Vec<u32>, String> {
        let (v, _, _) = self.acc_f32(idx)?;
        Ok(v.into_iter().map(|x| x as u32).collect())
    }
}

/// The glb primitive for each segment: by `..._segN_` material name, else by order.
fn prim_for_segments(g: &Glb, nseg: usize) -> Result<Vec<serde_json::Value>, String> {
    let meshes = g.json["meshes"].as_array().ok_or("glb has no meshes")?;
    let mut prims: Vec<serde_json::Value> = vec![];
    for m in meshes {
        for p in m["primitives"].as_array().ok_or("mesh without primitives")? {
            prims.push(p.clone());
        }
    }
    let mut out: Vec<Option<serde_json::Value>> = vec![None; nseg];
    let mut rest = vec![];
    for p in &prims {
        let name = p["material"].as_u64().and_then(|i| g.json["materials"][i as usize]["name"].as_str()).unwrap_or("");
        let seg = name.find("_seg").and_then(|i| name[i + 4..].split('_').next()).and_then(|s| s.parse::<usize>().ok());
        match seg {
            Some(s) if s < nseg && out[s].is_none() => out[s] = Some(p.clone()),
            _ => rest.push(p.clone()),
        }
    }
    let mut it = rest.into_iter();
    let mut res = vec![];
    for (i, o) in out.into_iter().enumerate() {
        res.push(o.or_else(|| it.next()).ok_or(format!("glb has no primitive for segment {i}"))?);
    }
    Ok(res)
}

fn put_f32s(out: &mut Vec<u8>, v: &[f32]) {
    for f in v {
        out.extend_from_slice(&f.to_le_bytes());
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l > 1e-12 { [a[0] / l, a[1] / l, a[2] / l] } else { a }
}

/// What the exporter writes for the weights and joints of vertex k (used to detect untouched vertices).
fn export_wj(s: &Seg, v: &Verts, k: usize) -> ([u16; 4], [f32; 4]) {
    let mut w = v.wgt[k];
    let mut j = [0u16; 4];
    for c in 0..4 {
        j[c] = s.remap.get(v.jnt[k][c] as usize).map(|r| r.1).unwrap_or(0);
        if w[c] <= 0.0 {
            j[c] = 0;
            w[c] = 0.0;
        }
    }
    let sum: f32 = w.iter().sum();
    if sum > 0.0 {
        for x in w.iter_mut() {
            *x /= sum;
        }
    } else {
        w[0] = 1.0;
    }
    (j, w)
}

struct ImportReport {
    changed_verts: usize,
    kept_verts: usize,
    segs_resized: usize,
}

fn put_u32(d: &mut [u8], o: usize, v: u32) {
    d[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

struct Item {
    orig_off: usize,
    orig_size: usize,
    bytes: Vec<u8>,
    off_at: usize,
    size_at: usize,
}

/// Lays out a buffer: keeps the original gaps between consecutive items, moves items to their new offsets
/// and patches the descriptor fields.
fn layout(items: &mut Vec<Item>, orig: &[u8], d: &mut Vec<u8>) -> Vec<u8> {
    items.sort_by_key(|i| i.orig_off);
    let mut out: Vec<u8> = Vec::new();
    let mut cursor = 0usize;
    for it in items.iter() {
        if it.orig_off > cursor {
            out.extend_from_slice(&orig[cursor..it.orig_off]);
        }
        put_u32(d, it.off_at, out.len() as u32);
        put_u32(d, it.size_at, it.bytes.len() as u32);
        out.extend_from_slice(&it.bytes);
        cursor = it.orig_off + it.orig_size;
    }
    if cursor < orig.len() {
        out.extend_from_slice(&orig[cursor..]);
    }
    out
}

/// Rebuilds the cluster: the front part is the original with descriptor fields patched; IB and VB are rebuilt.
fn import(m: &Model, glb: &[u8]) -> Result<(Vec<u8>, ImportReport), String> {
    let g = read_glb(glb)?;
    let prims = prim_for_segments(&g, m.segs.len())?;
    let seg_l = m.list("PMeshSegment").ok_or("no PMeshSegment")?;
    let (so, ss) = (seg_l.off, seg_l.obj_size);
    let db = m.list("PDataBlock").ok_or("no PDataBlock")?;
    let (dbo, dbs) = (db.off, db.obj_size);
    let mut d = m.d[..m.ib_start].to_vec();
    let (mut vb_items, mut ib_items): (Vec<Item>, Vec<Item>) = (vec![], vec![]);
    let mut rep = ImportReport { changed_verts: 0, kept_verts: 0, segs_resized: 0 };
    let mut bi = 0usize;
    for (si, s) in m.segs.iter().enumerate() {
        let prim = &prims[si];
        let at = &prim["attributes"];
        let get = |name: &str| -> Result<Option<(Vec<f32>, usize, usize)>, String> {
            at[name].as_u64().map(|a| g.acc_f32(a as usize)).transpose()
        };
        let ov = decode(m, s)?;
        let on = ov.pos.len();
        let (pos, n, _) = get("POSITION")?.ok_or(format!("segment {si}: glb primitive has no POSITION"))?;
        if n > 65535 {
            return Err(format!("segment {si}: {n} vertices, the index buffer holds 16 bit indices"));
        }
        let nrm = get("NORMAL")?;
        let uv = get("TEXCOORD_0")?;
        let tan = get("TANGENT")?;
        let col = get("COLOR_0")?;
        let jnt = get("JOINTS_0")?;
        let wgt = get("WEIGHTS_0")?;
        for (nm, a) in [("NORMAL", &nrm), ("TEXCOORD_0", &uv), ("TANGENT", &tan), ("COLOR_0", &col), ("JOINTS_0", &jnt), ("WEIGHTS_0", &wgt)] {
            if let Some((_, c, _)) = a {
                if *c != n {
                    return Err(format!("segment {si}: {nm} has {c} entries for {n} vertices"));
                }
            }
        }
        let idx = g.indices(prim["indices"].as_u64().ok_or(format!("segment {si}: primitive without indices"))? as usize)?;
        if prim["mode"].as_u64().unwrap_or(4) != 4 {
            return Err(format!("segment {si}: only triangle lists are supported"));
        }
        if idx.iter().any(|&x| x as usize >= n) {
            return Err(format!("segment {si}: index beyond the vertex count"));
        }
        // Handedness of the original binormal: sign of dot(cross(n, t), b).
        let rl = roles(s);
        let mut hand = 0.0f32;
        if on > 0 && ov.nrm.len() == on && ov.tan.len() == on {
            if let Some(bb) = rl.iter().position(|r| *r == Role::Bin) {
                let b = &s.blocks[bb];
                for k in 0..on.min(2000) {
                    let o = m.vb_start + b.off + k * 12;
                    let bv: [f32; 3] = core::array::from_fn(|c| f32at(&m.d, o + 4 * c));
                    let c = cross(ov.nrm[k], ov.tan[k]);
                    hand += c[0] * bv[0] + c[1] * bv[1] + c[2] * bv[2];
                }
            }
        }
        let hand = if hand < 0.0 { -1.0f32 } else { 1.0 };
        // Vertices equal to the original keep every original byte.
        let same_geom: Vec<bool> = (0..n)
            .map(|k| {
                k < on
                    && (0..3).all(|c| pos[k * 3 + c] == ov.pos[k][c])
                    && nrm.as_ref().map_or(true, |(v, _, _)| (0..3).all(|c| v[k * 3 + c] == ov.nrm[k][c]))
                    && uv.as_ref().map_or(true, |(v, _, _)| (0..2).all(|c| v[k * 2 + c] == ov.uv[k][c]))
                    && tan.as_ref().map_or(true, |(v, _, _)| (0..3).all(|c| v[k * 4 + c] == ov.tan[k][c]))
            })
            .collect();
        if n == on {
            rep.kept_verts += same_geom.iter().filter(|&&x| x).count();
            rep.changed_verts += same_geom.iter().filter(|&&x| !x).count();
        } else {
            rep.segs_resized += 1;
            rep.changed_verts += n;
        }
        let rawf = |blk: &Block, k: usize, w: usize| -> Option<Vec<u8>> {
            (k < on).then(|| m.d[m.vb_start + blk.off + k * w..m.vb_start + blk.off + (k + 1) * w].to_vec())
        };
        for (bk, blk) in s.blocks.iter().enumerate() {
            let w = blk.stride;
            // A block whose element count is not the vertex count (srb0102 has UV blocks of 3 per vertex)
            // is not edited per vertex: it keeps its bytes and its count.
            if blk.elems != on {
                if n != on {
                    return Err(format!("segment {si}: a stride {w} block holds {} entries for {on} vertices, so the vertex count cannot change", blk.elems));
                }
                let o = m.vb_start + blk.off;
                let b = dbo + (bi + bk) * dbs;
                vb_items.push(Item { orig_off: blk.off, orig_size: blk.size, bytes: m.d[o..o + blk.size].to_vec(), off_at: b + 19, size_at: b + 23 });
                continue;
            }
            let mut bytes: Vec<u8> = Vec::with_capacity(n * w);
            for k in 0..n {
                let raw = rawf(blk, k, w);
                match rl[bk] {
                    Role::Pos => {
                        if same_geom[k] { bytes.extend(raw.unwrap()) } else { put_f32s(&mut bytes, &pos[k * 3..k * 3 + 3]) }
                    }
                    Role::Nrm => match (&nrm, same_geom[k]) {
                        (_, true) => bytes.extend(raw.unwrap()),
                        (Some((v, _, _)), _) => put_f32s(&mut bytes, &v[k * 3..k * 3 + 3]),
                        (None, _) => bytes.extend(raw.ok_or(format!("segment {si}: new vertices need NORMAL"))?),
                    },
                    Role::Uv => match (&uv, same_geom[k]) {
                        (_, true) => bytes.extend(raw.unwrap()),
                        (Some((v, _, _)), _) => put_f32s(&mut bytes, &v[k * 2..k * 2 + 2]),
                        (None, _) => bytes.extend(raw.ok_or(format!("segment {si}: new vertices need TEXCOORD_0"))?),
                    },
                    Role::Tan => match (&tan, same_geom[k]) {
                        (_, true) => bytes.extend(raw.unwrap()),
                        (Some((v, _, _)), _) => put_f32s(&mut bytes, &v[k * 4..k * 4 + 3]),
                        (None, _) => bytes.extend(raw.ok_or(format!("segment {si}: new vertices need TANGENT"))?),
                    },
                    Role::Bin => {
                        if same_geom[k] {
                            bytes.extend(raw.unwrap())
                        } else {
                            let nv: [f32; 3] = nrm
                                .as_ref()
                                .map(|(v, _, _)| core::array::from_fn(|c| v[k * 3 + c]))
                                .unwrap_or_else(|| ov.nrm.get(k).copied().unwrap_or([0.0, 0.0, 1.0]));
                            let tv: [f32; 3] = tan
                                .as_ref()
                                .map(|(v, _, _)| core::array::from_fn(|c| v[k * 4 + c]))
                                .unwrap_or_else(|| ov.tan.get(k).copied().unwrap_or([1.0, 0.0, 0.0]));
                            let b = cross(nv, tv);
                            let b = norm3([b[0] * hand, b[1] * hand, b[2] * hand]);
                            put_f32s(&mut bytes, &b);
                        }
                    }
                    Role::Col => {
                        let keep = k < on
                            && col.as_ref().map_or(true, |(v, cc, _)| {
                                let _ = cc;
                                (0..4).all(|c| (v[k * 4 + c] * 255.0).round() as u8 == ov.col[k][c])
                            });
                        if keep {
                            bytes.extend(raw.unwrap())
                        } else if let Some((v, _, cc)) = &col {
                            let a = if *cc >= 4 { v[k * cc + 3] } else { 1.0 };
                            put_f32s(&mut bytes, &[v[k * cc], v[k * cc + 1], v[k * cc + 2], a]);
                        } else {
                            put_f32s(&mut bytes, &[1.0, 1.0, 1.0, 1.0]);
                        }
                    }
                    Role::Wgt | Role::Jnt => {
                        let want = if let (Some((jv, _, _)), Some((wv, _, _))) = (&jnt, &wgt) {
                            Some((
                                core::array::from_fn::<u16, 4, _>(|c| jv[k * 4 + c] as u16),
                                core::array::from_fn::<f32, 4, _>(|c| wv[k * 4 + c]),
                            ))
                        } else {
                            None
                        };
                        let keep = k < on
                            && want.map_or(true, |(wj, ww)| {
                                let (ej, ew) = export_wj(s, &ov, k);
                                ej == wj && ew.iter().zip(&ww).all(|(a, b)| (a - b).abs() <= 1e-6)
                            });
                        if keep {
                            bytes.extend(raw.unwrap());
                        } else {
                            let (wj, ww) = want.ok_or(format!("segment {si}: new or changed vertices need JOINTS_0 and WEIGHTS_0"))?;
                            let sum: f32 = ww.iter().sum();
                            let ww: [f32; 4] = if sum > 0.0 { core::array::from_fn(|c| ww[c] / sum) } else { [1.0, 0.0, 0.0, 0.0] };
                            if rl[bk] == Role::Wgt {
                                put_f32s(&mut bytes, &ww);
                            } else {
                                for c in 0..4 {
                                    if ww[c] <= 0.0 {
                                        bytes.push(0);
                                        continue;
                                    }
                                    let r = s.remap.iter().position(|r| r.1 == wj[c]).ok_or(format!(
                                        "segment {si}: joint {} is not in this segment's skin remap (a segment can only use its own bones)",
                                        wj[c]
                                    ))?;
                                    bytes.push(r as u8);
                                }
                            }
                        }
                    }
                    Role::Other => bytes.extend(raw.ok_or(format!("segment {si}: unknown vertex block of stride {w}"))?),
                }
            }
            let b = dbo + (bi + bk) * dbs;
            put_u32(&mut d, b + 4, n as u32);
            vb_items.push(Item { orig_off: blk.off, orig_size: blk.size, bytes, off_at: b + 19, size_at: b + 23 });
        }
        bi += s.blocks.len();
        let o = so + si * ss;
        let ix = o + 34;
        let mut ib = Vec::with_capacity(idx.len() * 2);
        for &x in &idx {
            ib.extend_from_slice(&(x as u16).to_le_bytes());
        }
        put_u32(&mut d, ix, idx.iter().copied().min().unwrap_or(0));
        put_u32(&mut d, ix + 4, idx.iter().copied().max().unwrap_or(0));
        put_u32(&mut d, ix + 8, idx.len() as u32);
        ib_items.push(Item { orig_off: s.ib_off, orig_size: s.ib_size, bytes: ib, off_at: ix + 19, size_at: ix + 23 });
    }
    let ib_new = layout(&mut ib_items, &m.d[m.ib_start..m.vb_start], &mut d);
    let vb_new = layout(&mut vb_items, &m.d[m.vb_start..], &mut d);
    put_u32(&mut d, 0x48, ib_new.len() as u32);
    put_u32(&mut d, 0x4c, vb_new.len() as u32);
    d.extend_from_slice(&ib_new);
    d.extend_from_slice(&vb_new);
    Ok((d, rep))
}

/// Test helper: `mutate <in.glb> <out.glb> scale|trim|grow` edits a glb to exercise import.
fn mutate(inp: &str, out: &str, how: &str) -> Result<(), String> {
    let mut g = read_glb(&fs::read(inp).map_err(|e| e.to_string())?)?;
    let prim = g.json["meshes"][0]["primitives"][0].clone();
    let pa = prim["attributes"]["POSITION"].as_u64().unwrap() as usize;
    let ia = prim["indices"].as_u64().unwrap() as usize;
    let bv = |g: &Glb, a: usize| {
        let acc = &g.json["accessors"][a];
        let v = &g.json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        (v["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize, acc["count"].as_u64().unwrap() as usize)
    };
    match how {
        "scale" => {
            let (o, n) = bv(&g, pa);
            for i in 0..n {
                let x = f32::from_le_bytes(g.bin[o + i * 12..o + i * 12 + 4].try_into().unwrap()) * 1.1;
                g.bin[o + i * 12..o + i * 12 + 4].copy_from_slice(&x.to_le_bytes());
            }
        }
        "trim" => {
            let c = g.json["accessors"][ia]["count"].as_u64().unwrap();
            g.json["accessors"][ia]["count"] = serde_json::json!(c - 30);
        }
        _ => return Err("scale|trim".into()),
    }
    let mut js = serde_json::to_vec(&g.json).map_err(|e| e.to_string())?;
    while js.len() % 4 != 0 { js.push(b' '); }
    let mut bin = g.bin.clone();
    while bin.len() % 4 != 0 { bin.push(0); }
    let mut o = Vec::new();
    o.extend_from_slice(b"glTF");
    o.extend_from_slice(&2u32.to_le_bytes());
    o.extend_from_slice(&((12 + 8 + js.len() + 8 + bin.len()) as u32).to_le_bytes());
    o.extend_from_slice(&(js.len() as u32).to_le_bytes());
    o.extend_from_slice(b"JSON");
    o.extend_from_slice(&js);
    o.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    o.extend_from_slice(b"BIN\0");
    o.extend_from_slice(&bin);
    fs::write(out, o).map_err(|e| e.to_string())
}
#[allow(dead_code)]
fn dump_jb(m: &Model) {
    if let Some(l) = m.list("PSkeletonJointBounds") {
        for i in 0..l.count {
            let o = l.off + i * l.obj_size;
            let w: Vec<String> = (0..l.obj_size / 4).map(|k| format!("{:x}", u32at(&m.d, o + 4 * k))).collect();
            println!("jb {i}: {}", w.join(" "));
        }
        println!("arrays: {:?}", &m.d[l.arrays_off..l.arrays_off + l.arrays_size.min(64)]);
    }
}
#[allow(dead_code)]
fn dump_w(m: &Model) {
    let s = &m.segs[41];
    for b in s.blocks.iter().filter(|b| b.stride == 16) {
        for i in (0..b.elems).step_by(60).take(8) {
            let o = m.vb_start + b.off + i * 16;
            println!("w{i}: {} {} {} {}  raw {:02x?}", f32at(&m.d, o), f32at(&m.d, o + 4), f32at(&m.d, o + 8), f32at(&m.d, o + 12), &m.d[o..o + 16]);
        }
        println!("--");
    }
}
#[allow(dead_code)]
fn dump_mesh(m: &Model) {
    let l = m.list("PMesh").unwrap();
    let c: Vec<u32> = (0..8).map(|k| u32at(&m.d, l.off + 5 * k)).collect();
    println!("PMesh counts@0,5,..: {:?} arrays_size {}", c, l.arrays_size);
    let n = (l.arrays_size / 4).min(160);
    let v: Vec<i32> = (0..n).map(|i| u32at(&m.d, l.arrays_off + 4 * i) as i32).collect();
    println!("{:?}", v);
}
#[allow(dead_code)]
fn dump_node(m: &Model) {
    let l = m.list("PNode").unwrap();
    for i in 0..l.count.min(12) {
        let o = l.off + i * l.obj_size;
        println!("node{i}: {:02x?}", &m.d[o..o + l.obj_size]);
    }
    let a = &m.d[l.arrays_off..l.arrays_off + l.arrays_size.min(200)];
    println!("{:?}", String::from_utf8_lossy(a));
}
