// texcheck: validate a mod's textures/ folder against texmap.tsv and (optionally) a game log.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const HELP: &str = "texcheck <mod dir | textures dir> --map texmap.tsv [--log game.log]
  Checks every <HASH>[_name].dds: hash known in texmap.tsv (and which original it replaces), a format the
  engine accepts (BC1-7, RGBA8, BGRA8), a full mip chain, same aspect ratio as the original, normals as
  BC5 or BC7, no two files for one hash. With --log (a run with FFXII_TEX_LOG=1) it also lists files the
  game applied and files it never asked for. Exit status is an error when any file FAILs.";

struct Dds {
    w: u32,
    h: u32,
    mips: u32,
    dxgi: u32,
}

fn rd(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}

fn parse_dds(d: &[u8]) -> Result<Dds, String> {
    if d.len() < 128 || &d[..4] != b"DDS " {
        return Err("not a DDS file".into());
    }
    let (h, w, mips) = (rd(d, 12), rd(d, 16), rd(d, 28).max(1));
    let four = &d[84..88];
    let dxgi = if four == b"DX10" {
        if d.len() < 148 {
            return Err("truncated DX10 header".into());
        }
        rd(d, 128)
    } else {
        match four {
            b"DXT1" => 71,
            b"DXT3" => 74,
            b"DXT5" => 77,
            b"ATI1" | b"BC4U" => 80,
            b"ATI2" | b"BC5U" => 83,
            _ if rd(d, 88) == 32 => 87, // uncompressed 32 bit
            _ => 0,
        }
    };
    Ok(Dds { w, h, mips, dxgi })
}

fn dxgi_name(f: u32) -> &'static str {
    match f {
        71 | 72 => "BC1",
        74 | 75 => "BC2",
        77 | 78 => "BC3",
        80 | 81 => "BC4",
        83 | 84 => "BC5",
        95 | 96 => "BC6H",
        98 | 99 => "BC7",
        28 | 29 => "RGBA8",
        87 | 91 => "BGRA8",
        _ => "unsupported",
    }
}

fn full_chain(w: u32, h: u32) -> u32 {
    32 - w.max(h).max(1).leading_zeros()
}

fn collect(dir: &Path, v: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        es.sort();
        for p in es {
            if p.is_dir() {
                collect(&p, v);
            } else if p.extension().map_or(false, |e| e.eq_ignore_ascii_case("dds")) {
                v.push(p);
            }
        }
    }
}

pub fn run(args: &[String]) -> Result<String, String> {
    let (mut dir, mut map, mut log) = (None::<String>, None::<String>, None::<String>);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--map" => { map = args.get(i + 1).cloned(); i += 1 }
            "--log" => { log = args.get(i + 1).cloned(); i += 1 }
            "--help" => return Ok(format!("{HELP}\n")),
            a => dir = Some(a.to_string()),
        }
        i += 1;
    }
    let (Some(dir), Some(map)) = (dir, map) else { return Ok(format!("{HELP}\n")) };
    let mut root = PathBuf::from(&dir);
    if root.join("textures").is_dir() {
        root = root.join("textures");
    }
    // hash -> (path, dxgi, w, h)
    let mut known: HashMap<String, (String, u32, u32, u32)> = HashMap::new();
    let t = std::fs::read_to_string(&map).map_err(|e| format!("{map}: {e}"))?;
    for l in t.lines().skip(1) {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() >= 5 && !c[1].is_empty() {
            known.insert(c[1].to_uppercase(), (c[0].to_string(), c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0), c[4].parse().unwrap_or(0)));
        }
    }
    let applied: Option<HashSet<String>> = log.as_ref().map(|p| {
        let t = String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned();
        let mut s = HashSet::new();
        for part in t.split("[tex] ").skip(1) {
            let h: String = part.chars().take(16).collect();
            if h.len() == 16 && part[16..].starts_with(' ') && part.contains("->") {
                s.insert(h.to_uppercase());
            }
        }
        s
    });
    let mut files = Vec::new();
    collect(&root, &mut files);
    let (mut ok, mut warn, mut fail) = (0, 0, 0);
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut o = String::new();
    let mut mine = HashSet::new();
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let stem = name.trim_end_matches(".dds").trim_end_matches(".DDS");
        let hash: String = stem.chars().take(16).collect::<String>().to_uppercase();
        let mut problems: Vec<(bool, String)> = Vec::new(); // (is_fail, text)
        if hash.len() != 16 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            problems.push((true, "name does not start with a 16 digit hash".into()));
        } else if stem.len() > 16 && !stem[16..].starts_with('_') {
            problems.push((true, "name must be <hash>.dds or <hash>_<anything>.dds".into()));
        }
        if let Some(prev) = seen.insert(hash.clone(), name.clone()) {
            problems.push((true, format!("second file for hash {hash} (also {prev}); only one is used")));
        }
        mine.insert(hash.clone());
        let mut desc = String::new();
        match std::fs::read(f).map_err(|e| e.to_string()).and_then(|d| parse_dds(&d)) {
            Err(e) => problems.push((true, e)),
            Ok(d) => {
                desc = format!("{}x{} {} mips {}", d.w, d.h, dxgi_name(d.dxgi), d.mips);
                if dxgi_name(d.dxgi) == "unsupported" || dxgi_name(d.dxgi) == "BC6H" {
                    problems.push((true, format!("format {} is not accepted by the engine", d.dxgi)));
                }
                if d.mips != full_chain(d.w, d.h) {
                    problems.push((false, format!("{} mips, a full chain is {}", d.mips, full_chain(d.w, d.h))));
                }
                match known.get(&hash) {
                    None => problems.push((false, "hash not in texmap.tsv (not a known original)".into())),
                    Some((path, _, ow, oh)) => {
                        desc.push_str(&format!(" <- {path}"));
                        if (d.w as u64) * (*oh as u64) != (d.h as u64) * (*ow as u64) {
                            problems.push((false, format!("aspect {}x{} differs from the original {ow}x{oh}", d.w, d.h)));
                        }
                        let nm = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if nm.ends_with("_n.dds.phyre") && !matches!(dxgi_name(d.dxgi), "BC5" | "BC7") {
                            problems.push((false, format!("normal map is {}, expected BC5 or BC7", dxgi_name(d.dxgi))));
                        }
                    }
                }
            }
        }
        if let Some(a) = &applied {
            if !a.contains(&hash) {
                problems.push((false, "the game never applied it in that log".into()));
            }
        }
        let st = if problems.iter().any(|p| p.0) { fail += 1; "FAIL" } else if !problems.is_empty() { warn += 1; "warn" } else { ok += 1; "ok" };
        o.push_str(&format!("{st:4} {name}  {desc}\n"));
        for (_, p) in &problems {
            o.push_str(&format!("       - {p}\n"));
        }
    }
    if let Some(a) = &applied {
        let extra = a.iter().filter(|h| !mine.contains(*h)).count();
        o.push_str(&format!("log: {} replacements applied, {} of them from other folders\n", a.len(), extra));
    }
    o.push_str(&format!("{} files: {ok} ok, {warn} warn, {fail} FAIL\n", files.len()));
    if fail > 0 {
        return Err(o);
    }
    Ok(o)
}
