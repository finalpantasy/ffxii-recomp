// Minimal reader for the game's VBF archive (see analysis/formats/vbf.md): look up a file by path and inflate it.
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

pub struct Vbf {
    f: File,
    // lowercase path -> (first block, size, offset)
    files: HashMap<String, (u32, u64, u64)>,
    blocks: Vec<u16>,
}

fn u32le(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}
fn u64le(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().unwrap())
}

impl Vbf {
    pub fn open(path: &str) -> Result<Vbf, String> {
        let mut f = File::open(path).map_err(|e| format!("{path}: {e}"))?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h).map_err(|e| e.to_string())?;
        if &h[..4] != b"SRYK" {
            return Err("not a VBF archive".into());
        }
        let header_len = u32le(&h, 4) as usize;
        let n = u64le(&h, 8) as usize;
        f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        let mut hd = vec![0u8; header_len];
        f.read_exact(&mut hd).map_err(|e| e.to_string())?;
        let rec0 = 0x10 + 16 * n;
        let names_at = rec0 + 32 * n;
        let names_size = u32le(&hd, names_at) as usize;
        let names = &hd[names_at + 4..names_at + names_size];
        let blocks_at = names_at + names_size;
        let blocks: Vec<u16> = hd[blocks_at..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let mut files = HashMap::with_capacity(n);
        for i in 0..n {
            let r = rec0 + 32 * i;
            let (bi, size, off, no) = (u32le(&hd, r), u64le(&hd, r + 8), u64le(&hd, r + 16), u64le(&hd, r + 24) as usize);
            let end = names[no..].iter().position(|&b| b == 0).unwrap_or(0) + no;
            let name = String::from_utf8_lossy(&names[no..end]).to_lowercase();
            files.insert(name, (bi, size, off));
        }
        Ok(Vbf { f, files, blocks })
    }

    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.files.keys().cloned().collect();
        v.sort();
        v
    }

    pub fn has(&self, path: &str) -> bool {
        self.files.contains_key(&norm(path))
    }

    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        let &(bi, size, off) = self.files.get(&norm(path)).ok_or_else(|| format!("{path} is not in the archive"))?;
        let nblk = ((size + 65535) / 65536) as usize;
        let mut out = Vec::with_capacity(size as usize);
        let mut pos = off;
        for k in 0..nblk {
            let expect = if k + 1 == nblk { (size - 65536 * k as u64) as usize } else { 65536 };
            let v = self.blocks.get(bi as usize + k).copied().ok_or("block table overrun")? as usize;
            let stored = if v == 0 { 65536 } else { v };
            self.f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; stored.min(if v == 0 { expect } else { stored })];
            self.f.read_exact(&mut buf).map_err(|e| e.to_string())?;
            if v == 0 || v == expect {
                out.extend_from_slice(&buf[..expect.min(buf.len())]);
            } else {
                let mut z = flate2::read::ZlibDecoder::new(&buf[..]);
                let before = out.len();
                z.read_to_end(&mut out).map_err(|e| format!("{path}: {e}"))?;
                if out.len() - before != expect {
                    return Err(format!("{path}: block {k} inflated to {} bytes, expected {expect}", out.len() - before));
                }
            }
            pos += if v == 0 { 65536 } else { v as u64 };
        }
        Ok(out)
    }
}

fn norm(p: &str) -> String {
    p.replace('\\', "/").trim_start_matches('/').to_lowercase()
}

/// `*` matches any run of characters (slashes too); `{a,b}` offers alternatives. Case-insensitive.
pub fn glob_match(pat: &str, text: &str) -> bool {
    fn expand(p: &str) -> Vec<String> {
        if let (Some(a), Some(b)) = (p.find('{'), p.find('}')) {
            if a < b {
                return p[a + 1..b].split(',').flat_map(|alt| expand(&format!("{}{}{}", &p[..a], alt, &p[b + 1..]))).collect();
            }
        }
        vec![p.to_string()]
    }
    fn m(p: &[u8], t: &[u8]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some((b'*', rest)) => (0..=t.len()).any(|i| m(rest, &t[i..])),
            Some((c, rest)) => t.first() == Some(c) && m(rest, &t[1..]),
        }
    }
    let t = text.to_lowercase();
    expand(&pat.to_lowercase()).iter().any(|p| m(p.as_bytes(), t.as_bytes()))
}
