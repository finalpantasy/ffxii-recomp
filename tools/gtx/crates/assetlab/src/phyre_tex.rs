use std::path::Path;

pub struct Meta {
    pub w: usize,
    pub h: usize,
    pub mips: usize,
    pub fmt: String,
    pub off: usize,
}

pub fn parse(d: &[u8]) -> Result<Meta, String> {
    let key = b"PTexture2D\0";
    let idx = d.windows(key.len()).rposition(|w| w == key).ok_or("no PTexture2D marker (not a texture?)")?;
    if idx < 20 {
        return Err("truncated header".into());
    }
    let u = |p: usize| u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
    let mips = u(idx - 20) + 1;
    let (w, h) = (u(idx - 8), u(idx - 4));
    let fs = idx + key.len();
    let fe = d[fs..].iter().position(|&b| b == 0).ok_or("no format string")? + fs;
    let fmt = String::from_utf8_lossy(&d[fs..fe]).into_owned();
    Ok(Meta { w, h, mips, fmt, off: fe + 1 + 37 })
}

fn mip_dims(m: &Meta) -> Vec<(usize, usize)> {
    let (mut w, mut h) = (m.w, m.h);
    (0..m.mips)
        .map(|_| {
            let r = (w, h);
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            r
        })
        .collect()
}

fn level_bytes(fmt: &str, w: usize, h: usize) -> Option<usize> {
    match fmt {
        "ARGB8" => Some(w * h * 4),
        "BC5" | "DXT5" => Some(w.div_ceil(4).max(1) * h.div_ceil(4).max(1) * 16),
        _ => None,
    }
}

/// Expected total pixel bytes for the whole chain; None for an unknown format.
fn chain_bytes(m: &Meta) -> Option<usize> {
    mip_dims(m).iter().map(|&(w, h)| level_bytes(&m.fmt, w, h)).sum()
}

fn bc4_palette(c0: u8, c1: u8) -> [u8; 8] {
    let (a, b) = (c0 as u32, c1 as u32);
    if c0 > c1 {
        [c0, c1, ((6 * a + b) / 7) as u8, ((5 * a + 2 * b) / 7) as u8, ((4 * a + 3 * b) / 7) as u8, ((3 * a + 4 * b) / 7) as u8, ((2 * a + 5 * b) / 7) as u8, ((a + 6 * b) / 7) as u8]
    } else {
        [c0, c1, ((4 * a + b) / 5) as u8, ((3 * a + 2 * b) / 5) as u8, ((2 * a + 3 * b) / 5) as u8, ((a + 4 * b) / 5) as u8, 0, 255]
    }
}

fn bc4_decode(block: &[u8], out: &mut [u8; 16]) {
    let pal = bc4_palette(block[0], block[1]);
    let mut bits = 0u64;
    for (i, b) in block[2..8].iter().enumerate() {
        bits |= (*b as u64) << (8 * i);
    }
    for (i, o) in out.iter_mut().enumerate() {
        *o = pal[((bits >> (3 * i)) & 7) as usize];
    }
}

fn bc4_encode(v: &[u8; 16]) -> [u8; 8] {
    let (c0, c1) = (*v.iter().max().unwrap(), *v.iter().min().unwrap());
    if c0 == c1 {
        return [c0, c1, 0, 0, 0, 0, 0, 0];
    }
    let pal = bc4_palette(c0, c1);
    let mut bits = 0u64;
    for (i, &x) in v.iter().enumerate() {
        let best = (0..8).min_by_key(|&j| (x as i32 - pal[j] as i32).abs()).unwrap();
        bits |= (best as u64) << (3 * i);
    }
    let mut o = [0u8; 8];
    o[0] = c0;
    o[1] = c1;
    o[2..8].copy_from_slice(&bits.to_le_bytes()[..6]);
    o
}

/// RGB565 endpoints and the four colors of a BC3 color block (always four-color mode).
fn bc1_palette(c0: u16, c1: u16) -> [[u8; 3]; 4] {
    let rgb = |c: u16| {
        let (r, g, b) = ((c >> 11) as u32, ((c >> 5) & 63) as u32, (c & 31) as u32);
        [(r << 3 | r >> 2) as u8, (g << 2 | g >> 4) as u8, (b << 3 | b >> 2) as u8]
    };
    let (a, b) = (rgb(c0), rgb(c1));
    let mix = |wa: u32, wb: u32| -> [u8; 3] { std::array::from_fn(|k| ((wa * a[k] as u32 + wb * b[k] as u32) / 3) as u8) };
    [a, b, mix(2, 1), mix(1, 2)]
}

/// Simple range-fit color block: endpoints from the per-channel bounds.
fn bc1_encode(px: &[[u8; 3]; 16]) -> [u8; 8] {
    let pack = |c: [u8; 3]| {
        let q = |v: u8, max: u32| (v as u32 * max + 127) / 255;
        ((q(c[0], 31) << 11) | (q(c[1], 63) << 5) | q(c[2], 31)) as u16
    };
    let hi: [u8; 3] = std::array::from_fn(|k| px.iter().map(|p| p[k]).max().unwrap());
    let lo: [u8; 3] = std::array::from_fn(|k| px.iter().map(|p| p[k]).min().unwrap());
    let (c0, c1) = (pack(hi), pack(lo));
    let pal = bc1_palette(c0, c1);
    let mut bits = 0u32;
    for (i, p) in px.iter().enumerate() {
        let best = (0..4).min_by_key(|&j| (0..3).map(|k| (p[k] as i32 - pal[j][k] as i32).pow(2)).sum::<i32>()).unwrap();
        bits |= (best as u32) << (2 * i);
    }
    let mut o = [0u8; 8];
    o[..2].copy_from_slice(&c0.to_le_bytes());
    o[2..4].copy_from_slice(&c1.to_le_bytes());
    o[4..].copy_from_slice(&bits.to_le_bytes());
    o
}

/// Decodes mip 0 to RGBA8. BC5 gives X, Y and a reconstructed Z in blue, alpha 255.
pub(crate) fn decode0(m: &Meta, d: &[u8]) -> Result<Vec<u8>, String> {
    let (w, h) = (m.w, m.h);
    let n = level_bytes(&m.fmt, w, h).ok_or(format!("unsupported format {}", m.fmt))?;
    let px = d.get(m.off..m.off + n).ok_or("file shorter than mip 0")?;
    let mut o = vec![255u8; w * h * 4];
    match m.fmt.as_str() {
        "ARGB8" => {
            for i in 0..w * h {
                o[i * 4] = px[i * 4 + 2];
                o[i * 4 + 1] = px[i * 4 + 1];
                o[i * 4 + 2] = px[i * 4];
                o[i * 4 + 3] = px[i * 4 + 3];
            }
        }
        "DXT5" => {
            let bw = w.div_ceil(4);
            for (bi, blk) in px.chunks(16).enumerate() {
                let (bx, by) = (bi % bw, bi / bw);
                let mut al = [0u8; 16];
                bc4_decode(&blk[..8], &mut al);
                let pal = bc1_palette(u16::from_le_bytes([blk[8], blk[9]]), u16::from_le_bytes([blk[10], blk[11]]));
                let bits = u32::from_le_bytes([blk[12], blk[13], blk[14], blk[15]]);
                for k in 0..16 {
                    let (x, y) = (bx * 4 + k % 4, by * 4 + k / 4);
                    if x < w && y < h {
                        let c = pal[((bits >> (2 * k)) & 3) as usize];
                        o[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], al[k]]);
                    }
                }
            }
        }
        _ => {
            let bw = w.div_ceil(4);
            for (bi, blk) in px.chunks(16).enumerate() {
                let (bx, by) = (bi % bw, bi / bw);
                let (mut xs, mut ys) = ([0u8; 16], [0u8; 16]);
                bc4_decode(&blk[..8], &mut xs);
                bc4_decode(&blk[8..], &mut ys);
                for k in 0..16 {
                    let (x, y) = (bx * 4 + k % 4, by * 4 + k / 4);
                    if x < w && y < h {
                        let (nx, ny) = (xs[k] as f32 / 255.0 * 2.0 - 1.0, ys[k] as f32 / 255.0 * 2.0 - 1.0);
                        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                        let p = (y * w + x) * 4;
                        o[p] = xs[k];
                        o[p + 1] = ys[k];
                        o[p + 2] = ((nz * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
    Ok(o)
}

fn downsample(src: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let mut o = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = ((x * 2).min(w - 1), (y * 2).min(h - 1));
            let (x1, y1) = ((x * 2 + 1).min(w - 1), (y * 2 + 1).min(h - 1));
            for k in 0..4 {
                let s = src[(y0 * w + x0) * 4 + k] as u32 + src[(y0 * w + x1) * 4 + k] as u32 + src[(y1 * w + x0) * 4 + k] as u32 + src[(y1 * w + x1) * 4 + k] as u32;
                o[(y * nw + x) * 4 + k] = ((s + 2) / 4) as u8;
            }
        }
    }
    o
}

/// Encodes an RGBA8 mip chain (box filter from `rgba` at the base size) in the texture's format.
pub(crate) fn encode_chain(m: &Meta, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut cur = rgba.to_vec();
    let dims = mip_dims(m);
    for (lv, &(w, h)) in dims.iter().enumerate() {
        if lv > 0 {
            let (pw, ph) = dims[lv - 1];
            cur = downsample(&cur, pw, ph, w, h);
        }
        match m.fmt.as_str() {
            "ARGB8" => {
                for p in cur.chunks(4) {
                    out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            "BC5" => {
                let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
                for by in 0..bh {
                    for bx in 0..bw {
                        let (mut xs, mut ys) = ([0u8; 16], [0u8; 16]);
                        for k in 0..16 {
                            let (x, y) = ((bx * 4 + k % 4).min(w - 1), (by * 4 + k / 4).min(h - 1));
                            xs[k] = cur[(y * w + x) * 4];
                            ys[k] = cur[(y * w + x) * 4 + 1];
                        }
                        out.extend_from_slice(&bc4_encode(&xs));
                        out.extend_from_slice(&bc4_encode(&ys));
                    }
                }
            }
            "DXT5" => {
                let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
                for by in 0..bh {
                    for bx in 0..bw {
                        let (mut al, mut rgb) = ([0u8; 16], [[0u8; 3]; 16]);
                        for k in 0..16 {
                            let (x, y) = ((bx * 4 + k % 4).min(w - 1), (by * 4 + k / 4).min(h - 1));
                            let p = &cur[(y * w + x) * 4..(y * w + x) * 4 + 4];
                            al[k] = p[3];
                            rgb[k] = [p[0], p[1], p[2]];
                        }
                        out.extend_from_slice(&bc4_encode(&al));
                        out.extend_from_slice(&bc1_encode(&rgb));
                    }
                }
            }
            f => return Err(format!("unsupported format {f}")),
        }
    }
    Ok(out)
}

pub(crate) fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8], alpha: bool) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr;
    if alpha {
        enc.set_color(png::ColorType::Rgba);
        wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(rgba).map_err(|e| e.to_string())
    } else {
        enc.set_color(png::ColorType::Rgb);
        wr = enc.write_header().map_err(|e| e.to_string())?;
        let rgb: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        wr.write_image_data(&rgb).map_err(|e| e.to_string())
    }
}

pub fn read_png(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    let n = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        _ => return Err("unsupported PNG color type".into()),
    };
    let mut o = Vec::with_capacity(w * h * 4);
    for p in buf[..w * h * n].chunks(n) {
        match n {
            1 => o.extend_from_slice(&[p[0], p[0], p[0], 255]),
            2 => o.extend_from_slice(&[p[0], p[0], p[0], p[1]]),
            3 => o.extend_from_slice(&[p[0], p[1], p[2], 255]),
            _ => o.extend_from_slice(p),
        }
    }
    Ok((w, h, o))
}

/// Builds a phyre file from `template` bytes and an RGBA image of the same size.
pub fn pack_bytes(template: &[u8], w: usize, h: usize, rgba: &[u8]) -> Result<(Vec<u8>, bool), String> {
    let m = parse(template)?;
    if (w, h) != (m.w, m.h) {
        return Err(format!("PNG is {w}x{h}, texture is {}x{}", m.w, m.h));
    }
    // Unchanged image: keep every original byte.
    let orig0 = decode0(&m, template)?;
    let cmp_alpha = m.fmt != "BC5";
    let same = orig0.chunks(4).zip(rgba.chunks(4)).all(|(a, b)| a[..3] == b[..3] && (!cmp_alpha || a[3] == b[3]));
    if same {
        return Ok((template.to_vec(), true));
    }
    let mut out = template[..m.off].to_vec();
    out.extend(encode_chain(&m, rgba)?);
    Ok((out, false))
}
