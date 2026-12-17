// datadiff: turn a whole-file data mod into the recomp's field-level patch format (src/text_merge.cpp),
// and check the round trip by applying the patch to the original.
use crate::textfmt::*;
use crate::vbf::Vbf;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const HELP: &str = "datadiff <original file> <modded file> [-o patch.txt] [--verify] [--prefix 'p 13 ']
datadiff --dir <original root | archive.vbf> <mod root> -o <out dir> [--verify] [--vbf archive.vbf]
  Turns a mod that ships whole files into patch lines (<mod>/patch/<archive path>.txt): changed strings as
  `key = text`, changed record fields as `p 13 r 1 0x1A u8 = 5` (u8/u16/u32 guessed from the aligned changes).
  Handles EBP2 scripts, st2e tables, word tables, packs such as battle_pack.bin, and loader-style section files
  (`X.dir/section_013.bin`, nested `section_061.bin.dir/section_004.bin`). Files with no text or records
  (images, scripts, other binaries) are listed in datadiff-report.txt as copies. Batch mode reads the
  originals from the archive (default: the Steam install's FFXII_TZA.vbf) or from an extracted root.
  --verify applies each generated patch to the original and compares with the modded bytes (exact bytes,
  bytes up to trailing zero padding, or the same units).";

pub static STRICT_ROOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub const DEFAULT_VBF: &str = "E:/SteamLibrary/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE/FFXII_TZA.vbf";

// --- diff ------------------------------------------------------------------------------------

struct DiffOut {
    lines: Vec<String>,
    skipped: Vec<String>,
}

fn strip_prefix_key(key: &str) -> (Option<usize>, String) {
    let t: Vec<&str> = key.split_whitespace().collect();
    if t.len() > 2 && t[0] == "p" {
        (t[1].parse().ok(), t[2..].join(" "))
    } else {
        (None, t.join(" "))
    }
}

fn field_lines(key: &str, old: &[u8], new: &[u8]) -> Vec<String> {
    let mut out = vec![];
    let n = old.len();
    let mut emit = |off: usize, w: usize| {
        let (ty, v) = match w {
            1 => ("u8", new[off] as u64),
            2 => ("u16", u16::from_le_bytes([new[off], new[off + 1]]) as u64),
            _ => ("u32", u32::from_le_bytes(new[off..off + 4].try_into().unwrap()) as u64),
        };
        out.push(format!("{key} 0x{off:X} {ty} = {v}"));
    };
    let ch = |i: usize| old[i] != new[i];
    let mut off = 0;
    while off + 4 <= n {
        let (a, b) = ((off..off + 2).filter(|&i| ch(i)).count(), (off + 2..off + 4).filter(|&i| ch(i)).count());
        if a + b >= 3 {
            emit(off, 4);
        } else {
            for (h, m) in [(off, a), (off + 2, b)] {
                if m == 2 {
                    emit(h, 2);
                } else if m == 1 {
                    emit(if ch(h) { h } else { h + 1 }, 1);
                }
            }
        }
        off += 4;
    }
    while off < n {
        if off + 2 <= n && ch(off) && ch(off + 1) {
            emit(off, 2);
            off += 2;
        } else {
            if ch(off) {
                emit(off, 1);
            }
            off += 1;
        }
    }
    out
}

fn unit_kind(container: Kind, key: &str) -> Kind {
    let (p, rest) = strip_prefix_key(key);
    if rest.starts_with("w ") {
        Kind::Words
    } else if p.is_some() {
        Kind::St2e
    } else {
        container
    }
}

fn split_unit(k: &str) -> (String, String, usize) {
    let t: Vec<&str> = k.split_whitespace().collect();
    let (pre, t) = if t.len() > 2 && t[0] == "p" { (format!("p {} ", t[1]), &t[2..]) } else { (String::new(), &t[..]) };
    match t[0] {
        "w" => (pre, format!("w {}", t[1]), t[2].parse().unwrap_or(0)),
        g => (pre, g.to_string(), t[1].parse().unwrap_or(0)),
    }
}

fn unit_key(pre: &str, g: &str, i: usize) -> String {
    format!("{pre}{g} {i}")
}

/// Which entries of `a` survive in `b` (b shorter): minimal-cost alignment with deletions only.
fn align(a: &[&Bytes], b: &[&Bytes]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    const INF: u32 = u32::MAX / 2;
    let sub = |x: &Bytes, y: &Bytes| -> u32 {
        if x == y {
            return 0;
        }
        let pre = x.iter().zip(y.iter()).take_while(|(p, q)| p == q).count();
        let suf = x.iter().rev().zip(y.iter().rev()).take_while(|(p, q)| p == q).count();
        let mx = x.len().max(y.len()).max(1);
        200 - ((pre + suf).min(mx) * 190 / mx) as u32
    };
    let mut dp = vec![INF; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    dp[at(0, 0)] = 0;
    for i in 1..=n {
        for j in 0..=m.min(i) {
            let mut best = dp[at(i - 1, j)].saturating_add(100);
            if j > 0 {
                best = best.min(dp[at(i - 1, j - 1)].saturating_add(sub(a[i - 1], b[j - 1])));
            }
            dp[at(i, j)] = best;
        }
    }
    let (mut i, mut j, mut out) = (n, m, vec![]);
    while i > 0 && j > 0 {
        if dp[at(i, j)] == dp[at(i - 1, j - 1)].saturating_add(sub(a[i - 1], b[j - 1])) {
            out.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        } else {
            i -= 1;
        }
    }
    out.reverse();
    out
}

fn diff_units(uo: &RawUnits, um: &RawUnits, container: Kind) -> Result<DiffOut, String> {
    type G<'a> = BTreeMap<(String, String), BTreeMap<usize, &'a Bytes>>;
    fn group(u: &RawUnits) -> G<'_> {
        let mut g: G = BTreeMap::new();
        for (k, v) in u {
            let (p, gr, i) = split_unit(k);
            g.entry((p, gr)).or_default().insert(i, v);
        }
        g
    };
    let (go, gm) = (group(uo), group(um));
    if go.keys().ne(gm.keys()) {
        return Err(format!("the unit lists differ ({} units in the original, {} in the mod)", uo.len(), um.len()));
    }
    let mut d = DiffOut { lines: vec![], skipped: vec![] };
    let mut strmap: BTreeMap<String, (Vec<(usize, usize)>, usize, usize)> = BTreeMap::new();
    let compare = |d: &mut DiffOut, pre: &str, g: &str, i: usize, a: &Bytes, b: &Bytes| -> Result<(), String> {
        if a == b {
            return Ok(());
        }
        let key = unit_key(pre, g, i);
        if g == "r" {
            if a.len() != b.len() {
                return Err(format!("record {key} changes size"));
            }
            d.lines.extend(field_lines(&key, a, b));
        } else {
            match text_for(unit_kind(container, &key), b, a) {
                Some(t) => d.lines.push(format!("{key} = {t}")),
                None => d.skipped.push(key),
            }
        }
        Ok(())
    };
    for ((pre, g), a) in &go {
        if g == "r" {
            continue;
        }
        let b = &gm[&(pre.clone(), g.clone())];
        let (av, bv): (Vec<&Bytes>, Vec<&Bytes>) = (a.values().copied().collect(), b.values().copied().collect());
        let pairs: Vec<(usize, usize)> = if av.len() == bv.len() {
            (0..av.len()).map(|i| (i, i)).collect()
        } else if bv.len() < av.len() {
            align(&av, &bv)
        } else {
            return Err(format!("{pre}{g}: the mod has more entries ({} > {}); adding entries is not supported", bv.len(), av.len()));
        };
        let kept: BTreeSet<usize> = pairs.iter().map(|p| p.0).collect();
        for i in 0..av.len() {
            if !kept.contains(&i) {
                d.lines.push(format!("remove {}", unit_key(pre, g, i)));
            }
        }
        for &(i, j) in &pairs {
            compare(&mut d, pre, g, i, av[i], bv[j])?;
        }
        if g == "s" {
            strmap.insert(pre.clone(), (pairs, av.len(), bv.len()));
        }
    }
    for ((pre, g), a) in &go {
        if g != "r" {
            continue;
        }
        let b = &gm[&(pre.clone(), g.clone())];
        let (av, bv): (Vec<&Bytes>, Vec<&Bytes>) = (a.values().copied().collect(), b.values().copied().collect());
        let paired = strmap.get(pre).filter(|(p, n, m)| av.len() == *n && bv.len() == *m && p.len() < *n);
        let pairs: Vec<(usize, usize)> = if let Some((p, _, _)) = paired {
            p.clone()
        } else if av.len() == bv.len() {
            (0..av.len()).map(|i| (i, i)).collect()
        } else if bv.len() < av.len() {
            for i in bv.len()..av.len() {
                d.lines.push(format!("remove {}", unit_key(pre, "r", i)));
            }
            (0..bv.len()).map(|i| (i, i)).collect()
        } else {
            return Err(format!("{pre}r: the mod has more records"));
        };
        for (i, j) in pairs {
            compare(&mut d, pre, "r", i, av[i], bv[j])?;
        }
    }
    Ok(d)
}

fn runs(a: &[u8], b: &[u8]) -> (usize, usize) {
    let (mut r, mut bytes, mut inr) = (0, 0, false);
    for i in 0..a.len().min(b.len()) {
        if a[i] != b[i] {
            bytes += 1;
            if !inr {
                r += 1;
            }
            inr = true;
        } else {
            inr = false;
        }
    }
    (r, bytes)
}

/// Changed bytes outside an EBP2 file's text section (script code and tables): (ranges, bytes) or None when
/// the layout moved.
fn ebp_code_changes(a: &[u8], b: &[u8]) -> Option<(usize, usize)> {
    let (ea, eb) = (ebp_read(a)?, ebp_read(b)?);
    if ea.t != eb.t {
        return None;
    }
    let (ae, be) = (ebp_section_end(a, ea.t), ebp_section_end(b, eb.t));
    let t = ea.t as usize;
    let (r1, b1) = runs(&a[..t], &b[..t]);
    if a.len() - ae != b.len() - be {
        return None;
    }
    let (r2, b2) = runs(&a[ae..], &b[be..]);
    Some((r1 + r2, b1 + b2))
}

// --- patch text: parse and apply (the verify side) ----------------------------------------------

struct Field {
    key: String,
    off: usize,
    ty: String,
    val: u64,
}

#[derive(Default)]
struct Patch {
    strings: BTreeMap<String, String>,
    fields: Vec<Field>,
    rm_records: Vec<String>,
    rm_strings: BTreeSet<String>,
    edits: Vec<(usize, usize, Bytes)>,
    files: BTreeMap<usize, String>,
    adds: BTreeMap<usize, String>,
}

fn parse_patch(text: &str) -> Result<Patch, String> {
    let mut p = Patch::default();
    for (no, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let w: Vec<&str> = t.split_whitespace().collect();
        if w[0] == "remove" {
            let key = w[1..].join(" ");
            if strip_prefix_key(&key).1.starts_with("r ") {
                p.rm_records.push(key);
            } else {
                p.rm_strings.insert(key);
            }
            continue;
        }
        if w[0] == "e" {
            let k: usize = w.get(1).and_then(|x| x.parse().ok()).ok_or(format!("line {}: bad section", no + 1))?;
            if w.get(2) == Some(&"file") {
                p.files.insert(k, t[t.find("file").unwrap() + 4..].trim().to_string());
            } else {
                let off = w.get(2).and_then(|x| parse_num(x)).ok_or(format!("line {}: bad offset", no + 1))?;
                let hex: Vec<u8> = w.iter().skip(4).map(|h| u8::from_str_radix(h, 16).map_err(|_| format!("line {}: bad hex", no + 1))).collect::<Result<_, _>>()?;
                p.edits.push((k, off, hex));
            }
            continue;
        }
        let eq = line.find('=').ok_or(format!("line {}: no '='", no + 1))?;
        let left: Vec<&str> = line[..eq].split_whitespace().collect();
        // field line: <record key> <off> <type> = <value>
        if left.len() >= 4 && matches!(left[left.len() - 1], "u8" | "u16" | "u32") {
            let n = left.len();
            let val = parse_num(line[eq + 1..].trim()).ok_or(format!("line {}: bad value", no + 1))? as u64;
            p.fields.push(Field {
                key: left[..n - 2].join(" "),
                off: parse_num(left[n - 2]).ok_or(format!("line {}: bad offset", no + 1))?,
                ty: left[n - 1].to_string(),
                val,
            });
            continue;
        }
        let mut at = eq + 1;
        if line.as_bytes().get(at) == Some(&b' ') {
            at += 1;
        }
        if left.len() == 3 && left[0] == "add" && left[1] == "s" {
            let j: usize = left[2].parse().map_err(|_| format!("line {}: bad string index", no + 1))?;
            p.adds.insert(j, line[at..].to_string());
            continue;
        }
        p.strings.insert(left.join(" "), line[at..].to_string());
    }
    Ok(p)
}

fn parse_num(s: &str) -> Option<usize> {
    if let Some(h) = s.strip_prefix("0x") {
        usize::from_str_radix(h, 16).ok()
    } else {
        s.parse().ok()
    }
}

/// Apply a patch to a whole original file. `base` is the folder section files are read from.
fn apply_patch(orig: &[u8], text: &str, base: &Path) -> Result<Bytes, String> {
    let p = parse_patch(text)?;
    let mut out = orig.to_vec();
    let text_part = !p.adds.is_empty() || !p.strings.is_empty() || !p.fields.is_empty() || !p.rm_strings.is_empty() || !p.rm_records.is_empty();
    if text_part {
        let kind = detect(orig);
        let units = units(orig)?;
        let mut rep = RawUnits::new();
        for (key, t) in &p.strings {
            let old = units.get(key).ok_or(format!("no unit '{key}'"))?;
            let raw = encode_unit(unit_kind(kind, key), &unescape(t)?, old).map_err(|e| format!("{key}: {e}"))?;
            rep.insert(key.clone(), raw);
        }
        for (j, t) in &p.adds {
            let raw = encode_unit(Kind::Ebp, &unescape(t)?, &[]).map_err(|e| format!("add s {j}: {e}"))?;
            rep.insert(format!("a {j}"), raw);
        }
        for f in &p.fields {
            let mut cur = match rep.get(&f.key) {
                Some(b) => b.clone(),
                None => units.get(&f.key).ok_or(format!("no record '{}'", f.key))?.clone(),
            };
            let w = match f.ty.as_str() { "u8" => 1, "u16" => 2, _ => 4 };
            if f.off + w > cur.len() {
                return Err(format!("{} +0x{:X} is outside the record", f.key, f.off));
            }
            cur[f.off..f.off + w].copy_from_slice(&f.val.to_le_bytes()[..w]);
            rep.insert(f.key.clone(), cur);
        }
        if !rep.is_empty() || !p.rm_strings.is_empty() {
            out = rebuild(orig, &rep, &p.rm_strings)?;
        }
        let mut per: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for r in &p.rm_records {
            let (pk, rest) = strip_prefix_key(r);
            let idx = rest.strip_prefix("r ").and_then(|x| x.parse::<usize>().ok()).ok_or(format!("bad remove '{r}'"))?;
            per.entry(pk.map(|k| format!("p {k}")).unwrap_or_default()).or_default().push(idx);
        }
        for (prefix, drop) in per {
            out = remove_records(&out, &prefix, &drop)?;
        }
    }
    // Pack containers: whole sections from files, byte edits on top.
    if !out.starts_with(b"EBP2") && (!p.files.is_empty() || !p.edits.is_empty()) {
        let mut secs = pack_sections(&out).ok_or("not a pack container")?;
        let mut ks: BTreeSet<usize> = p.edits.iter().map(|e| e.0).collect();
        ks.extend(p.files.keys().copied());
        for k in ks {
            let mut sec = match p.files.get(&k) {
                Some(f) => std::fs::read(base.join(f)).map_err(|e| format!("{f}: {e}"))?,
                None => secs.get(k).ok_or(format!("no pack section {k}"))?.clone(),
            };
            for (_, off, hex) in p.edits.iter().filter(|x| x.0 == k) {
                if off + hex.len() > sec.len() {
                    return Err(format!("e {k} 0x{off:X}: outside the section"));
                }
                sec[*off..off + hex.len()].copy_from_slice(hex);
            }
            *secs.get_mut(k).ok_or(format!("no pack section {k}"))? = sec;
        }
        return Ok(pack_build(&secs));
    }
    // EBP2 code sections: a section file first, the byte edits on top.
    let mut ks: BTreeSet<usize> = p.edits.iter().map(|e| e.0).collect();
    ks.extend(p.files.keys().copied());
    for k in ks {
        let (s, e) = ebp_section_range(&out, k).ok_or(format!("no EBP2 section {k}"))?;
        let mut sec = match p.files.get(&k) {
            Some(f) => std::fs::read(base.join(f)).map_err(|e| format!("{f}: {e}"))?,
            None => out[s..e].to_vec(),
        };
        for (_, off, hex) in p.edits.iter().filter(|x| x.0 == k) {
            if off + hex.len() > sec.len() {
                return Err(format!("e {k} 0x{off:X}: outside the section"));
            }
            sec[*off..off + hex.len()].copy_from_slice(hex);
        }
        out = ebp_replace_section(&out, k, &sec)?;
    }
    Ok(out)
}

// --- single file ------------------------------------------------------------------------------

fn prefixed(kind: Kind, b: &[u8], prefix: &str) -> RawUnits {
    let mut o = RawUnits::new();
    units_kind(kind, b, prefix, &mut o);
    o
}

fn diff_whole(orig: &[u8], modb: &[u8], prefix: &str) -> Result<(DiffOut, String), String> {
    let (ko, km) = (detect(orig), detect(modb));
    if ko == Kind::None || ko != km {
        return Err(format!("not the same text format ({ko:?} / {km:?})"));
    }
    let d = diff_units(&prefixed(ko, orig, prefix), &prefixed(km, modb, prefix), ko)?;
    let mut note = String::new();
    if ko == Kind::Ebp {
        match ebp_code_changes(orig, modb) {
            Some((0, _)) => {}
            Some((r, b)) => note = format!("script code: {r} changed ranges, {b} bytes (not patchable)"),
            None => note = "script layout moved (code size changed; not patchable)".into(),
        }
    }
    Ok((d, note))
}

fn header(path: &str) -> String {
    format!("# datadiff of {path}\n")
}

fn level(rebuilt: &[u8], modb: &[u8], kind: Kind) -> &'static str {
    if rebuilt == modb {
        return "exact";
    }
    let z = |b: &[u8]| {
        let n = b.iter().rev().take_while(|&&x| x == 0).count();
        b[..b.len() - n].to_vec()
    };
    if z(rebuilt) == z(modb) {
        return "padding";
    }
    if kind != Kind::None && prefixed(kind, rebuilt, "") == prefixed(kind, modb, "") {
        return "units";
    }
    "FAIL"
}

pub fn run(args: &[String]) -> Result<String, String> {
    let mut pos = vec![];
    let (mut out, mut vbf, mut prefix, mut dir, mut verify) = (None, None, String::new(), false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--out" => out = it.next().cloned(),
            "--vbf" => vbf = it.next().cloned(),
            "--prefix" => prefix = it.next().cloned().unwrap_or_default(),
            "--dir" => dir = true,
            "--cat" => {
                let p = it.next().ok_or("--cat needs an archive path")?;
                let mut v = Vbf::open(vbf.as_deref().unwrap_or(DEFAULT_VBF))?;
                let b = v.read(p)?;
                let o = out.clone().ok_or("--cat needs -o <file>")?;
                std::fs::write(&o, &b).map_err(|e| e.to_string())?;
                return Ok(format!("{} bytes to {o}", b.len()));
            }
            "--verify" => verify = true,
            x if x.starts_with('-') => return Err(format!("unknown flag {x}\n{HELP}")),
            _ => pos.push(a.clone()),
        }
    }
    if dir {
        if pos.len() != 2 {
            return Err(HELP.into());
        }
        return batch(&pos[0], &pos[1], out.as_deref(), vbf.as_deref(), verify);
    }
    if pos.len() != 2 {
        return Err(HELP.into());
    }
    let (orig, modb) = (std::fs::read(&pos[0]).map_err(|e| e.to_string())?, std::fs::read(&pos[1]).map_err(|e| e.to_string())?);
    let (d, note) = diff_whole(&orig, &modb, &prefix)?;
    let mut text = header(&pos[1]);
    for l in &d.lines {
        text.push_str(l);
        text.push('\n');
    }
    let mut msg = format!("{} patch lines", d.lines.len());
    if !d.skipped.is_empty() {
        msg += &format!(", {} units not expressible as text ({})", d.skipped.len(), d.skipped.iter().take(5).cloned().collect::<Vec<_>>().join("; "));
    }
    if !note.is_empty() {
        msg += &format!("; {note}");
    }
    if let Some(o) = &out {
        std::fs::write(o, &text).map_err(|e| e.to_string())?;
        msg += &format!("; wrote {o}");
    }
    if verify {
        if !prefix.is_empty() {
            return Err("--verify needs whole-file mode (no --prefix)".into());
        }
        let r = apply_patch(&orig, &text, out.as_deref().and_then(|o| Path::new(o).parent()).unwrap_or(Path::new(".")))?;
        msg += &format!("; verify: {}", level(&r, &modb, detect(&modb)));
    }
    Ok(msg)
}

// --- batch ------------------------------------------------------------------------------------

enum Source {
    Vbf(Vbf),
    Dir(PathBuf),
}

impl Source {
    fn read(&mut self, path: &str) -> Option<Bytes> {
        match self {
            Source::Vbf(v) => v.read(path).ok(),
            Source::Dir(d) => std::fs::read(d.join(path)).ok(),
        }
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

enum Input {
    Whole(PathBuf),
    Section(usize, PathBuf),
    Sub(usize, usize, PathBuf),
    EbpText(PathBuf),
    EbpCode(usize, PathBuf),
}

#[derive(Default)]
struct Container {
    lines: Vec<String>,
    inputs: Vec<Input>,
    files: Vec<(String, Bytes)>,
}

fn section_no(name: &str) -> Option<usize> {
    name.strip_prefix("section_")?.split('.').next()?.parse().ok()
}

pub(crate) fn batch(orig: &str, modroot: &str, out: Option<&str>, vbf: Option<&str>, verify: bool) -> Result<String, String> {
    let out = out.ok_or("batch mode needs -o <out dir>")?;
    let mut src = if orig.to_lowercase().ends_with(".vbf") {
        Source::Vbf(Vbf::open(orig)?)
    } else if Path::new(orig).is_dir() {
        Source::Dir(PathBuf::from(orig))
    } else {
        Source::Vbf(Vbf::open(vbf.unwrap_or(DEFAULT_VBF))?)
    };
    let root = PathBuf::from(modroot);
    let mut files = vec![];
    walk(&root, &mut files);
    std::panic::set_hook(Box::new(|_| {}));

    let mut containers: BTreeMap<String, Container> = BTreeMap::new();
    let mut report: Vec<String> = vec![];
    let (mut n_in, mut n_unchanged, mut n_patched, mut n_copy, mut n_new, mut n_err) = (0, 0, 0, 0, 0, 0);
    let mut lines_total = 0;
    let mut skipped_units = 0;
    let mut copies_by_ext: BTreeMap<String, usize> = BTreeMap::new();
    let mut code_note = 0;
    let mut ebp_code_hashes: BTreeSet<u64> = BTreeSet::new();
    let mut cache: BTreeMap<String, Option<Bytes>> = BTreeMap::new();
    let mut bin_sections: BTreeMap<String, BTreeMap<usize, Bytes>> = BTreeMap::new();
    let mut slot_secs: BTreeMap<String, BTreeMap<usize, Bytes>> = BTreeMap::new();
    let mut plain_copies: Vec<(String, Bytes)> = vec![];

    for f in &files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let arch = match rel.find("ff12data/") {
            Some(i) => rel[i + 9..].to_string(),
            None => rel.clone(),
        };
        let name_l = arch.to_lowercase();
        if STRICT_ROOT.load(std::sync::atomic::Ordering::SeqCst) && !name_l.starts_with("ps2data/") && !name_l.starts_with("gamedata/") {
            continue;
        }
        if matches!(Path::new(&name_l).extension().and_then(|e| e.to_str()), Some("lua" | "xml" | "txt" | "md" | "ini" | "json")) && !name_l.contains("ps2data") && !name_l.contains("gamedata") {
            continue; // mod scripts and docs, not game data
        }
        n_in += 1;
        let modb = std::fs::read(f).map_err(|e| e.to_string())?;
        let mut status = String::new();
        let mut nlines = 0usize;

        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(String, usize), String> {
            // Section files of the External File Loader.
            if let Some(i) = arch.find(".dir/") {
                let base = &arch[..i];
                let rest = &arch[i + 5..];
                let (first, tail) = match rest.find(".dir/") {
                    Some(j) => (&rest[..j + 4], Some(&rest[j + 5..])),
                    None => (rest, None),
                };
                let k = section_no(first).ok_or("unrecognized section name")?;
                let orig_c = cache.entry(base.to_string()).or_insert_with(|| src.read(base)).clone().ok_or("container is not in the original data")?;
                if tail.is_none() && orig_c.starts_with(b"EBP2") {
                    let (s, e) = ebp_section_range(&orig_c, k).ok_or("EBP2 section is empty or out of range")?;
                    let sec = &orig_c[s..e];
                    if sec == &modb[..] {
                        return Ok(("unchanged".into(), 0));
                    }
                    // Section 2 is the text table: diff its strings.
                    if k == 2 {
                        let (uo, um) = (ebp_text_section_units(sec).ok_or("bad original text section")?, ebp_text_section_units(&modb).ok_or("bad modded text section")?);
                        let mut d = DiffOut { lines: vec![], skipped: vec![] };
                        // Pairs (original index, mod index) that line up; strings the mod
                        // adds become `add s <final index>`, strings it drops `remove s <i>`.
                        let (ro, rm): (Vec<&Bytes>, Vec<&Bytes>) = (uo.iter().map(|u| &u.raw).collect(), um.iter().map(|u| &u.raw).collect());
                        let pairs: Vec<(usize, usize)> = if uo.len() == um.len() {
                            (0..uo.len()).map(|i| (i, i)).collect()
                        } else if um.len() > uo.len() {
                            align(&rm, &ro).into_iter().map(|(m, o)| (o, m)).collect()
                        } else {
                            align(&ro, &rm)
                        };
                        if pairs.len() != uo.len().min(um.len()) {
                            return Err(format!("text section has {} strings, the original {}, and they do not line up", um.len(), uo.len()));
                        }
                        let (mut mo, mut mm) = (vec![false; uo.len()], vec![false; um.len()]);
                        for &(o, m) in &pairs {
                            mo[o] = true;
                            mm[m] = true;
                            if uo[o].raw != um[m].raw {
                                match text_for(Kind::Ebp, &um[m].raw, &uo[o].raw) {
                                    Some(t) => d.lines.push(format!("s {o} = {t}")),
                                    None => d.skipped.push(format!("s {o}")),
                                }
                            }
                        }
                        for (o, kept) in mo.iter().enumerate() {
                            if !kept {
                                d.lines.push(format!("remove s {o}"));
                            }
                        }
                        for (m, kept) in mm.iter().enumerate() {
                            if !kept {
                                match text_for(Kind::Ebp, &um[m].raw, &[]) {
                                    Some(t) => d.lines.push(format!("add s {m} = {t}")),
                                    None => d.skipped.push(format!("add s {m}")),
                                }
                            }
                        }
                        skipped_units += d.skipped.len();
                        let c = containers.entry(base.to_string()).or_default();
                        c.lines.extend(d.lines.iter().cloned());
                        c.inputs.push(Input::EbpText(f.clone()));
                        return Ok((if d.skipped.is_empty() { "patched".into() } else { format!("patched; {} units not expressible", d.skipped.len()) }, d.lines.len()));
                    }
                    // Same-size code: byte ranges; resized or mostly rewritten sections: a section file.
                    let mut ranges: Vec<(usize, Vec<u8>)> = vec![];
                    if sec.len() == modb.len() {
                        let mut i = 0;
                        while i < sec.len() {
                            if sec[i] == modb[i] {
                                i += 1;
                                continue;
                            }
                            let mut j = i + 1;
                            let mut last = i;
                            while j < sec.len() && j - last <= 3 {
                                if sec[j] != modb[j] {
                                    last = j;
                                }
                                j += 1;
                            }
                            ranges.push((i, modb[i..=last].to_vec()));
                            i = last + 1;
                        }
                    }
                    let changed: usize = ranges.iter().map(|r| r.1.len()).sum();
                    let c = containers.entry(base.to_string()).or_default();
                    c.inputs.push(Input::EbpCode(k, f.clone()));
                    if sec.len() == modb.len() && ranges.len() <= 400 && changed * 4 <= sec.len() {
                        let mut n = 0;
                        for (off, bytes) in &ranges {
                            for (ci, ch) in bytes.chunks(32).enumerate() {
                                c.lines.push(format!("e {k} 0x{:X} = {}", off + ci * 32, ch.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")));
                                n += 1;
                            }
                        }
                        return Ok((format!("patched; script code section {k}: {} ranges, {changed} bytes", ranges.len()), n));
                    }
                    let stem = Path::new(base).file_name().and_then(|s| s.to_str()).unwrap_or("script");
                    let name = format!("{stem}.e{k}.bin");
                    c.files.push((name.clone(), modb.clone()));
                    c.lines.push(format!("e {k} file {name}"));
                    let _ = ebp_code_hashes.insert(0);
                    return Ok((format!("patched; script code section {k} as a section file ({} -> {} bytes)", sec.len(), modb.len()), 1));
                }
                let secs = match pack_sections(&orig_c) {
                    Some(s) => s,
                    None => {
                        if tail.is_none() {
                            if let Some(lay) = slot_layout(&orig_c) {
                                let (s, e) = slot_range(&orig_c, &lay, k).ok_or(format!("{} section {k} is empty or out of range in the original", lay.name))?;
                                if orig_c[s..e] == modb[..] {
                                    return Ok(("unchanged".into(), 0));
                                }
                                slot_secs.entry(base.to_string()).or_default().insert(k, modb.clone());
                                return Ok((format!("copy: {} section {k} ({} -> {} bytes), merged into a whole container file under files/", lay.name, e - s, modb.len()), 0));
                            }
                        }
                        if tail.is_none() && plain_pack_offsets(&orig_c).is_some() {
                            bin_sections.entry(base.to_string()).or_default().insert(k, modb.clone());
                            return Ok(("copy: binary section, merged into a whole container file".into(), 0));
                        }
                        plain_copies.push((arch.clone(), modb.clone()));
                        return Ok((format!("copy: section of a container with no text or records, whole section file under files/ (.{})", Path::new(base).extension().and_then(|e| e.to_str()).unwrap_or("")), 0));
                    }
                };
                let sec = secs.get(k).ok_or("section out of range")?;
                if let Some(t) = tail {
                    let m = section_no(t).ok_or("unrecognized sub-section name")?;
                    if section_kind(sec) != Kind::Words {
                        return Err("sub-sections of a section that is not a word table".into());
                    }
                    let tabs = words_read(&trim(sec));
                    let old_e = tabs.get(m).ok_or("sub-table out of range")?;
                    if !is_str_tab(&modb, 0, modb.len()) {
                        return Err("sub-section is not a word sub-table".into());
                    }
                    let new_e = subtable_entries(&modb, 0);
                    if new_e == *old_e {
                        return Ok(("unchanged".into(), 0));
                    }
                    if new_e.len() > old_e.len() {
                        return Err(format!("sub-table has {} entries, the original {}: adding entries is not supported", new_e.len(), old_e.len()));
                    }
                    let mut d = DiffOut { lines: vec![], skipped: vec![] };
                    let (ov, nv): (Vec<&Bytes>, Vec<&Bytes>) = (old_e.iter().collect(), new_e.iter().collect());
                    let pairs: Vec<(usize, usize)> = if ov.len() == nv.len() { (0..ov.len()).map(|i| (i, i)).collect() } else { align(&ov, &nv) };
                    let kept: BTreeSet<usize> = pairs.iter().map(|p| p.0).collect();
                    for e in 0..ov.len() {
                        if !kept.contains(&e) {
                            d.lines.push(format!("remove p {k} w {m} {e}"));
                        }
                    }
                    for &(e, j) in &pairs {
                        let (a, b) = (ov[e], nv[j]);
                        if a == b {
                            continue;
                        }
                        let key = format!("p {k} w {m} {e}");
                        match text_for(Kind::Words, b, a) {
                            Some(t) => d.lines.push(format!("{key} = {t}")),
                            None => { if std::env::var("DD_DEBUG").is_ok() { eprintln!("SKIP {key} old={:02x?} new={:02x?}", a, b); } d.skipped.push(key) }
                        }
                    }
                    skipped_units += d.skipped.len();
                    let c = containers.entry(base.to_string()).or_default();
                    c.lines.extend(d.lines.iter().cloned());
                    c.inputs.push(Input::Sub(k, m, f.clone()));
                    return Ok((if d.skipped.is_empty() { "patched".into() } else { format!("patched; {} units not expressible", d.skipped.len()) }, d.lines.len()));
                }
                if *sec == modb {
                    return Ok(("unchanged".into(), 0));
                }
                let (so, sm) = (if sec.starts_with(b"st2e") { Kind::St2e } else { section_kind(sec) }, detect(&modb));
                let sm = if modb.starts_with(b"st2e") { Kind::St2e } else if words_end(&modb) != 0 { Kind::Words } else { sm };
                if so == Kind::None || so != sm {
                    // A section that is not text or records: its bytes as a section file.
                    let stem = Path::new(base).file_name().and_then(|s| s.to_str()).unwrap_or("pack");
                    let name = format!("{stem}.e{k}.bin");
                    let c = containers.entry(base.to_string()).or_default();
                    c.files.push((name.clone(), modb.clone()));
                    c.lines.push(format!("e {k} file {name}"));
                    c.inputs.push(Input::Section(k, f.clone()));
                    return Ok((format!("patched; binary pack section {k} as a section file ({} -> {} bytes)", sec.len(), modb.len()), 1));
                }
                let pre = format!("p {k} ");
                let (a, b) = if so == Kind::Words { (trim(sec), trim(&modb)) } else { (sec.clone(), modb.clone()) };
                let d = diff_units(&prefixed(so, &a, &pre), &prefixed(sm, &b, &pre), so)?;
                skipped_units += d.skipped.len();
                let c = containers.entry(base.to_string()).or_default();
                c.lines.extend(d.lines.iter().cloned());
                c.inputs.push(Input::Section(k, f.clone()));
                let n = d.lines.len();
                return Ok((if n == 0 && d.skipped.is_empty() { "unchanged (units)".into() } else if d.skipped.is_empty() { "patched".into() } else { format!("patched; {} units not expressible", d.skipped.len()) }, n));
            }
            // Whole files.
            let orig_b = match cache.entry(arch.clone()).or_insert_with(|| src.read(&arch)).clone() {
                Some(b) => b,
                None => { plain_copies.push((arch.clone(), modb.clone())); return Ok(("new: not in the original data".into(), 0)) }
            };
            if orig_b == modb {
                return Ok(("unchanged".into(), 0));
            }
            let (ko, km) = (detect(&orig_b), detect(&modb));
            if ko == Kind::None || ko != km {
                let (r, b) = if orig_b.len() == modb.len() { runs(&orig_b, &modb) } else { (0, 0) };
                plain_copies.push((arch.clone(), modb.clone()));
                return Ok((format!("copy: no text or records ({} -> {} bytes{})", orig_b.len(), modb.len(), if b > 0 { format!(", {r} changed ranges") } else { String::new() }), 0));
            }
            let (d, note) = diff_whole(&orig_b, &modb, "")?;
            skipped_units += d.skipped.len();
            let n = d.lines.len();
            let c = containers.entry(arch.clone()).or_default();
            c.lines.extend(d.lines);
            c.inputs.push(Input::Whole(f.clone()));
            let mut s = if n == 0 && d.skipped.is_empty() { "unchanged (units)".to_string() } else { "patched".to_string() };
            if !d.skipped.is_empty() {
                s += &format!("; {} units not expressible", d.skipped.len());
            }
            if !note.is_empty() {
                s += &format!("; {note}");
            }
            Ok((s, n))
        }));
        match res {
            Ok(Ok((s, n))) => {
                status = s;
                nlines = n;
            }
            Ok(Err(e)) => status = format!("error: {e}"),
            Err(_) => status = "error: parser panic (malformed file)".into(),
        }
        if status.starts_with("unchanged") {
            n_unchanged += 1;
        } else if status.starts_with("patched") {
            n_patched += 1;
            lines_total += nlines;
            if status.contains("script code") || status.contains("layout moved") {
                code_note += 1;
            }
        } else if status.starts_with("copy") {
            n_copy += 1;
            let ext = Path::new(&arch).extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
            *copies_by_ext.entry(ext).or_default() += 1;
        } else if status.starts_with("new") {
            n_new += 1;
        } else {
            n_err += 1;
        }
        report.push(format!("{status}\t{nlines}\t{arch}"));
    }

    // Whole-file copies: files with no text or records, new files, and plain packs with replaced sections.
    let (mut files_written, mut bin_ok, mut bin_fail, mut slot_ok, mut slot_fail) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let put_file = |rel: &str, bytes: &[u8]| -> Result<(), String> {
        let p = Path::new(out).join("files").join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(p, bytes).map_err(|e| e.to_string())
    };
    for (rel, bytes) in &plain_copies {
        put_file(rel, bytes)?;
        files_written += 1;
    }
    for (path, repl) in &bin_sections {
        let orig_b = src.read(path).ok_or(format!("{path}: original not found"))?;
        match splice_pack(&orig_b, repl) {
            Some(b) => {
                let o = plain_pack_offsets(&b).unwrap_or_default();
                let ok = repl.iter().all(|(k, want)| o.get(*k + 1).map_or(false, |&e| b.get(o[*k]..e) == Some(&want[..])));
                if ok { bin_ok += repl.len() } else { bin_fail += repl.len() }
                put_file(path, &b)?;
                files_written += 1;
            }
            None => bin_fail += repl.len(),
        }
    }
    for (path, repl) in &slot_secs {
        let orig_b = src.read(path).ok_or(format!("{path}: original not found"))?;
        let lay = slot_layout(&orig_b).ok_or(format!("{path}: no slot table"))?;
        let mut cur = orig_b.clone();
        let mut fail = false;
        for (k, sec) in repl {
            match slot_replace(&cur, &lay, *k, sec) {
                Ok(b) => cur = b,
                Err(_) => fail = true,
            }
        }
        let ok = !fail
            && slot_check(&cur, &lay).is_ok()
            && repl.iter().all(|(k, want)| {
                slot_range(&cur, &lay, *k).map_or(false, |(s, e)| cur[s..e].starts_with(want) && cur[s + want.len()..e].iter().all(|&b| b == 0))
            });
        if ok { slot_ok += repl.len() } else { slot_fail += repl.len() }
        put_file(path, &cur)?;
        files_written += 1;
    }
    // Write the patch files.
    let mut written = 0;
    for (path, c) in &containers {
        if c.lines.is_empty() {
            continue;
        }
        let p = Path::new(out).join("patch").join(format!("{path}.txt"));
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut t = header(path);
        for l in &c.lines {
            t.push_str(l);
            t.push('\n');
        }
        std::fs::write(&p, t).map_err(|e| e.to_string())?;
        for (name, bytes) in &c.files {
            std::fs::write(p.parent().unwrap().join(name), bytes).map_err(|e| e.to_string())?;
        }
        written += 1;
    }

    // Verify: read each patch back, apply it to the original, compare with every input of that container.
    let mut vcounts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut vfail: Vec<String> = vec![];
    if verify {
        for (path, c) in &containers {
            let orig_b = match src.read(path) {
                Some(b) => b,
                None => continue,
            };
            let text = if c.lines.is_empty() {
                String::new()
            } else {
                std::fs::read_to_string(Path::new(out).join("patch").join(format!("{path}.txt"))).map_err(|e| e.to_string())?
            };
            let rebuilt = if text.is_empty() { Ok(orig_b.clone()) } else { { let base = Path::new(out).join("patch").join(path); let base = base.parent().unwrap().to_path_buf(); std::panic::catch_unwind(|| apply_patch(&orig_b, &text, &base)).unwrap_or(Err("panic".into())) } };
            for inp in &c.inputs {
                let (label, got, want): (String, Result<Bytes, String>, Bytes) = match inp {
                    Input::Whole(f) => (f.display().to_string(), rebuilt.clone(), std::fs::read(f).unwrap_or_default()),
                    Input::Section(k, f) => {
                        let want = std::fs::read(f).unwrap_or_default();
                        let got = rebuilt.clone().and_then(|r| pack_sections(&r).and_then(|s| s.get(*k).cloned()).ok_or("no such section".to_string()));
                        (f.display().to_string(), got, want)
                    }
                    Input::EbpCode(k, f) => {
                        let want = std::fs::read(f).unwrap_or_default();
                        let got = rebuilt.clone().and_then(|r| ebp_section_range(&r, *k).map(|(s, e)| r[s..e].to_vec()).ok_or("no such section".to_string()));
                        (f.display().to_string(), got, want)
                    }
                    Input::EbpText(f) => {
                        let want = std::fs::read(f).unwrap_or_default();
                        let got = rebuilt.clone().and_then(|r| ebp_section_range(&r, 2).map(|(s, e)| r[s..e].to_vec()).ok_or("no text section".to_string()));
                        (f.display().to_string(), got, want)
                    }
                    Input::Sub(k, m, f) => {
                        let want = std::fs::read(f).unwrap_or_default();
                        let got = rebuilt.clone().and_then(|r| {
                            let s = pack_sections(&r).and_then(|s| s.get(*k).cloned()).ok_or("no such section".to_string())?;
                            let t = words_read(&trim(&s));
                            t.get(*m).map(|e| subtable_build(e)).ok_or("no such sub-table".to_string())
                        });
                        (f.display().to_string(), got, want)
                    }
                };
                match got {
                    Ok(g) => {
                        let kind = if want.starts_with(b"st2e") { Kind::St2e } else if words_end(&want) != 0 { Kind::Words } else { detect(&want) };
                        let mut lv = level(&g, &want, kind);
                        if lv == "FAIL" && matches!(inp, Input::EbpText(_)) {
                            let u = |b: &[u8]| ebp_text_section_units(b).map(|v| v.into_iter().map(|x| x.raw).collect::<Vec<_>>());
                            if u(&g).is_some() && u(&g) == u(&want) {
                                lv = "units";
                            }
                        }
                        *vcounts.entry(lv).or_default() += 1;
                        if lv == "FAIL" {
                            if std::env::var("DD_DEBUG").is_ok() && is_str_tab(&want, 0, want.len()) && is_str_tab(&g, 0, g.len()) {
                                let (a, b) = (subtable_entries(&g, 0), subtable_entries(&want, 0));
                                for (i, (x, y)) in a.iter().zip(&b).enumerate() { if x != y { eprintln!("ENTRY {i} built={x:02x?} mod={y:02x?}"); break; } }
                                eprintln!("ENTRIES built {} mod {}", a.len(), b.len());
                            }
                            let fd = g.iter().zip(&want).position(|(a, b)| a != b).map(|p| p.to_string()).unwrap_or("-".into());
                            vfail.push(format!("FAIL (bytes differ: built {} bytes, mod {} bytes, first difference at {fd})\t{label}", g.len(), want.len()));
                        }
                    }
                    Err(e) => {
                        *vcounts.entry("FAIL").or_default() += 1;
                        vfail.push(format!("FAIL ({e})\t{label}"));
                    }
                }
            }
        }
    }

    let mut rep = report.join("\n");
    rep.push('\n');
    if !vfail.is_empty() {
        rep.push_str("\nverify failures:\n");
        rep.push_str(&vfail.join("\n"));
        rep.push('\n');
    }
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::fs::write(Path::new(out).join("datadiff-report.txt"), rep).map_err(|e| e.to_string())?;

    let mut s = format!(
        "{n_in} files in: {n_patched} became patch lines ({lines_total} lines in {written} patch files), {n_unchanged} identical to the original, {n_copy} cannot be patched (copies), {n_new} new files, {n_err} errors"
    );
    if skipped_units > 0 {
        s += &format!("; {skipped_units} units not expressible as text");
    }
    s += &format!("\nwhole files under files/: {files_written} ({} plain copies, {} plain-pack containers with {} spliced sections)", plain_copies.len(), bin_sections.len(), bin_sections.values().map(|v| v.len()).sum::<usize>());
    if verify {
        s += &format!("; spliced sections verified: {bin_ok} ok, {bin_fail} failed; slot-table containers rebuilt: {} files, {} sections ({slot_ok} ok, {slot_fail} failed)", slot_secs.len(), slot_secs.values().map(|v| v.len()).sum::<usize>());
    }
    if !copies_by_ext.is_empty() {
        s += &format!("\ncopies by extension: {}", copies_by_ext.iter().map(|(e, n)| format!(".{e} {n}")).collect::<Vec<_>>().join(", "));
    }
    if verify {
        s += &format!("\nverify: {}", vcounts.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "));
    }
    s += &format!("\nreport: {}", Path::new(out).join("datadiff-report.txt").display());
    Ok(s)
}
