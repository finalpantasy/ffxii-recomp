//! Minimal binary PPM (P6) reader and comparison, enough for the dev port's `shot`.
pub struct Ppm {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Ppm {
    /// FNV-1a 64 over dimensions and pixels.
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut feed = |b: u8| {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        };
        for b in (self.w as u32).to_le_bytes().into_iter().chain((self.h as u32).to_le_bytes()) {
            feed(b);
        }
        for &b in &self.px {
            feed(b);
        }
        h
    }
}

pub fn parse_ppm(d: &[u8]) -> Result<Ppm, String> {
    let mut f: Vec<String> = Vec::new();
    let mut i = 0;
    while f.len() < 4 {
        while i < d.len() && d[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = i;
        while i < d.len() && !d[i].is_ascii_whitespace() {
            i += 1;
        }
        if s == i {
            return Err("truncated header".into());
        }
        f.push(String::from_utf8_lossy(&d[s..i]).into_owned());
    }
    i += 1; // one whitespace byte after maxval
    if f[0] != "P6" || f[3] != "255" {
        return Err(format!("not an 8-bit P6 PPM ({} .. {})", f[0], f[3]));
    }
    let w: usize = f[1].parse().map_err(|_| "bad width")?;
    let h: usize = f[2].parse().map_err(|_| "bad height")?;
    let n = w * h * 3;
    if d.len() < i + n {
        return Err(format!("pixel data short: {} of {n}", d.len().saturating_sub(i)));
    }
    Ok(Ppm { w, h, px: d[i..i + n].to_vec() })
}

/// (mean absolute difference as a fraction of 255, fraction of pixels with any channel off by more than 8)
pub fn diff(a: &Ppm, b: &Ppm) -> Result<(f64, f64), String> {
    if a.w != b.w || a.h != b.h {
        return Err(format!("size differs: {}x{} against {}x{}", a.w, a.h, b.w, b.h));
    }
    let sum: u64 = a.px.iter().zip(&b.px).map(|(x, y)| x.abs_diff(*y) as u64).sum();
    let changed = a
        .px
        .chunks(3)
        .zip(b.px.chunks(3))
        .filter(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| p.abs_diff(*q) > 8))
        .count();
    let n = a.px.len().max(1) as f64;
    let r = |v: f64| (v * 1e6).round() / 1e6;
    Ok((r(sum as f64 / n / 255.0), r(changed as f64 / (a.w * a.h).max(1) as f64)))
}
