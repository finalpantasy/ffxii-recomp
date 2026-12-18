//! PhyreEngine RGBA16F cube maps <-> DDS (DX10 header), a standard open format that keeps the floats.
//! The payload is six faces, each with its full mip chain, the order DDS uses, so the bytes are copied.

const BPP: usize = 8;
const FOURCC_DX10: &[u8] = b"DX10";
const DXGI_R16G16B16A16_FLOAT: u32 = 10;

pub struct Cube {
    pub size: usize,
    pub mips: usize,
    pub off: usize,
}

pub fn is_cube(d: &[u8]) -> bool {
    let k = b"PTextureCubeMap\0";
    d.windows(k.len()).any(|w| w == k)
}

/// Bytes of one face with its mips.
pub fn face_bytes(size: usize, mips: usize) -> usize {
    (0..mips).map(|l| (size >> l).max(1).pow(2) * BPP).sum()
}

pub fn parse(d: &[u8]) -> Result<Cube, String> {
    let key = b"PTextureCubeMap\0";
    let idx = d.windows(key.len()).rposition(|w| w == key).ok_or("no PTextureCubeMap marker")?;
    if idx < 20 {
        return Err("truncated header".into());
    }
    let u = |p: usize| u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
    let (mips, size) = (u(idx - 12).wrapping_add(1), u(idx - 4));
    let fs = idx + key.len();
    let fe = d[fs..].iter().position(|&b| b == 0).ok_or("no format string")? + fs;
    let fmt = String::from_utf8_lossy(&d[fs..fe]).into_owned();
    if fmt != "RGBA16F" {
        return Err(format!("unsupported cube map format {fmt}"));
    }
    if size == 0 || size > 16384 || mips == 0 || mips > 15 {
        return Err(format!("odd cube map header (size {size}, mips {mips})"));
    }
    let off = fe + 1 + 37;
    if d.len().checked_sub(off) != Some(6 * face_bytes(size, mips)) {
        return Err(format!("payload is not six {size}px faces with {mips} mips"));
    }
    Ok(Cube { size, mips, off })
}

pub fn to_dds(c: &Cube, d: &[u8]) -> Vec<u8> {
    let mut h = [0u32; 31];
    h[0] = 124;
    h[1] = 0x2100F; // caps, height, width, pitch, pixel format, mip count
    h[2] = c.size as u32;
    h[3] = c.size as u32;
    h[4] = (c.size * BPP) as u32;
    h[6] = c.mips as u32;
    h[18] = 32; // pixel format size
    h[19] = 4; // FOURCC
    h[20] = u32::from_le_bytes(FOURCC_DX10.try_into().unwrap());
    h[26] = 0x40_1008; // complex, texture, mipmap
    h[27] = 0xFE00; // cube map, all faces
    let mut o = b"DDS ".to_vec();
    for v in h.iter().copied().chain([DXGI_R16G16B16A16_FLOAT, 3, 4, 1, 0]) {
        o.extend(v.to_le_bytes());
    }
    o.extend_from_slice(&d[c.off..]);
    o
}

/// DDS + original as template -> bytes. Size, mips and format must match the template.
pub fn from_dds(c: &Cube, template: &[u8], dds: &[u8]) -> Result<Vec<u8>, String> {
    let u = |p: usize| dds.get(p..p + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()));
    if !dds.starts_with(b"DDS ") || dds.get(84..88) != Some(FOURCC_DX10) || u(128) != Some(DXGI_R16G16B16A16_FLOAT) {
        return Err("want a DDS with a DX10 header in R16G16B16A16_FLOAT".into());
    }
    if u(12) != Some(c.size as u32) || u(16) != Some(c.size as u32) || u(28) != Some(c.mips as u32) || u(112) != Some(0xFE00) {
        return Err("DDS size, mip count or faces differ from the original cube map".into());
    }
    let body = &dds[148..];
    if body.len() != template.len() - c.off {
        return Err("DDS payload size differs from the original".into());
    }
    let mut o = template[..c.off].to_vec();
    o.extend_from_slice(body);
    Ok(o)
}
