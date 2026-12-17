//! `dxbc <file|dir> [--out DIR] [--grep TEXT]`: disassemble DXBC shader blobs (for example the
//! `sh-<stage>-<hash>.dxbc` files FFXII_D3D_DUMP_SHADERS=1 writes) with the system
//! d3dcompiler_47.dll's D3DDisassemble, so the output matches fxc listings.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

#[cfg(windows)]
fn disassemble(data: &[u8]) -> Result<String, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
    type Dis = unsafe extern "system" fn(*const c_void, usize, u32, *const u8, *mut *mut c_void) -> i32;
    unsafe {
        let lib = LoadLibraryA(b"d3dcompiler_47.dll\0".as_ptr());
        if lib.is_null() {
            return Err("d3dcompiler_47.dll not found".into());
        }
        let f = GetProcAddress(lib, b"D3DDisassemble\0".as_ptr()).ok_or("no D3DDisassemble")?;
        let f: Dis = std::mem::transmute(f);
        let mut blob: *mut c_void = std::ptr::null_mut();
        // 0x40 = D3D_DISASM_ENABLE_INSTRUCTION_NUMBERING
        let hr = f(data.as_ptr() as *const c_void, data.len(), 0x40, std::ptr::null(), &mut blob);
        if hr < 0 || blob.is_null() {
            return Err(format!("D3DDisassemble failed: 0x{:08X}", hr as u32));
        }
        // ID3DBlob vtable: QueryInterface, AddRef, Release, GetBufferPointer, GetBufferSize
        let vt = *(blob as *const *const usize);
        let get_ptr: unsafe extern "system" fn(*mut c_void) -> *const u8 = std::mem::transmute(*vt.add(3));
        let get_size: unsafe extern "system" fn(*mut c_void) -> usize = std::mem::transmute(*vt.add(4));
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vt.add(2));
        let s = String::from_utf8_lossy(std::slice::from_raw_parts(get_ptr(blob), get_size(blob))).into_owned();
        release(blob);
        Ok(s.trim_end_matches('\0').to_string())
    }
}

#[cfg(not(windows))]
fn disassemble(_: &[u8]) -> Result<String, String> {
    Err("dxbc: Windows only".into())
}

pub fn run(args: &[String]) -> Result<String, String> {
    let (mut out, mut grep, mut inputs) = (None::<String>, None::<String>, Vec::new());
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => { out = args.get(i + 1).cloned(); i += 1 }
            "--grep" => { grep = args.get(i + 1).cloned(); i += 1 }
            a => inputs.push(a.to_string()),
        }
        i += 1;
    }
    if inputs.is_empty() {
        return Err("dxbc: usage: dxbc <file|dir> [--out DIR] [--grep TEXT]".into());
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for inp in &inputs {
        let p = PathBuf::from(inp);
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
                .map_err(|e| format!("{inp}: {e}"))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().map_or(false, |e| e == "dxbc"))
                .collect();
            v.sort();
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    let mut report = String::new();
    for f in &files {
        let data = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let text = disassemble(&data).map_err(|e| format!("{}: {e}", f.display()))?;
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(g) = &grep {
            if !text.contains(g.as_str()) {
                continue;
            }
        }
        match &out {
            Some(d) => {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                let p = Path::new(d).join(format!("{name}.txt"));
                std::fs::write(&p, &text).map_err(|e| e.to_string())?;
                report.push_str(&format!("{} ({} lines)\n", p.display(), text.lines().count()));
            }
            None if files.len() == 1 => return Ok(text),
            None => report.push_str(&format!("{name}: {} lines\n", text.lines().count())),
        }
    }
    if report.is_empty() {
        report.push_str("no shader matched\n");
    }
    Ok(report)
}

/// `shaders <dir> [--log game.log] [--hash H] [--sort size|draws]`: one row per dumped shader with
/// stage, hash, bytes, instruction lines, constant buffers, textures, sample and discard counts;
/// with `--log`, also the passes (and draw counts) that used it in the logged frame. `--hash H`
/// prints that shader's full disassembly instead (any case, prefix allowed).
pub fn shaders(args: &[String]) -> Result<String, String> {
    let (mut dir, mut log, mut hash, mut sort) = (None::<String>, None::<String>, None::<String>, "size".to_string());
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--log" => { log = args.get(i + 1).cloned(); i += 1 }
            "--hash" => { hash = args.get(i + 1).map(|s| s.to_lowercase()); i += 1 }
            "--sort" => { sort = args.get(i + 1).cloned().unwrap_or(sort); i += 1 }
            a => dir = Some(a.to_string()),
        }
        i += 1;
    }
    let dir = dir.ok_or("shaders: usage: shaders <dir> [--log game.log] [--hash H] [--sort size|draws]")?;
    // hash (lowercase) -> list of "pNN(draws)"
    let mut used: std::collections::HashMap<String, (Vec<String>, u32)> = Default::default();
    if let Some(l) = &log {
        let text = std::fs::read_to_string(l).map_err(|e| format!("{l}: {e}"))?;
        for line in text.lines() {
            let Some(p) = line.find("[passlog] f") else { continue };
            let t: Vec<&str> = line[p + 9..].split_whitespace().collect();
            let get = |k: &str| t.iter().position(|x| *x == k).and_then(|i| t.get(i + 1)).map(|s| s.to_lowercase());
            let (Some(pn), Some(draws)) = (t.get(1), get("draws").and_then(|s| s.parse::<u32>().ok())) else { continue };
            for k in ["vs", "ps"] {
                if let Some(h) = get(k) {
                    if h.chars().any(|c| c != '0') {
                        let e = used.entry(h).or_default();
                        e.0.push(format!("{pn}({draws})"));
                        e.1 += draws;
                    }
                }
            }
        }
    }
    let mut rows = Vec::new();
    for e in std::fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = n.strip_prefix("sh-").and_then(|r| r.strip_suffix(".dxbc")) else { continue };
        let h = rest.split('-').nth(1).unwrap_or("").to_lowercase();
        if let Some(want) = &hash {
            if !h.starts_with(want.as_str()) {
                continue;
            }
            let data = std::fs::read(e.path()).map_err(|e| e.to_string())?;
            return disassemble(&data);
        }
        let data = std::fs::read(e.path()).map_err(|e| e.to_string())?;
        let t = disassemble(&data).unwrap_or_default();
        let c = |k: &str| t.lines().filter(|l| l.trim_start().starts_with(k)).count();
        let stage = t.lines().next().unwrap_or("?").to_string();
        let u = used.get(&h).cloned().unwrap_or_default();
        rows.push((h, stage, data.len(), t.lines().count(), c("dcl_constantbuffer"), c("dcl_resource"), c("sample"), c("discard"), u));
    }
    if hash.is_some() {
        return Err("shaders: no shader with that hash".into());
    }
    if sort == "draws" {
        rows.sort_by(|a, b| b.8 .1.cmp(&a.8 .1));
    } else {
        rows.sort_by(|a, b| b.2.cmp(&a.2));
    }
    let mut o = String::from("hash             stage   bytes  lines  cb  tex  smp  dis  passes\n");
    for (h, st, by, ln, cb, tx, sm, di, u) in rows {
        let pl = if u.0.is_empty() { String::new() } else { format!("{} draws: {}", u.1, u.0.iter().take(6).cloned().collect::<Vec<_>>().join(" ")) };
        o.push_str(&format!("{h:16} {st:7} {by:6} {ln:6} {cb:3} {tx:4} {sm:4} {di:4}  {pl}\n"));
    }
    Ok(o)
}
