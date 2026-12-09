use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

const TITLE: &[u8] = b"FINAL FANTASY XII THE ZODIAC AGE";
pub const CRC_START: usize = 0x8;
pub const CRC_END: usize = 0xE200;

#[derive(Debug)]
pub struct Save {
    pub image: Vec<u8>,
    pub rotation: u32,
}

pub fn decode(blob: &[u8]) -> Result<Save, String> {
    if blob.len() < 14 || &blob[..4] != b"SAFH" {
        return Err("not an FFXII save (missing SAFH header)".into());
    }
    let size = u32::from_le_bytes(blob[4..8].try_into().unwrap()) as usize;
    let rotation = u32::from_le_bytes(blob[8..12].try_into().unwrap());
    if size == 0 || size > 16 * 1024 * 1024 || rotation >= 32 {
        return Err("unexpected save header".into());
    }
    let mut compressed = blob[12..].to_vec();
    rc4(&key(rotation), &mut compressed);
    if compressed.first() != Some(&0x78) {
        return Err("decryption failed (no zlib header)".into());
    }
    let decoder = ZlibDecoder::new(compressed.as_slice());
    let mut image = Vec::with_capacity(size);
    decoder
        .take(size as u64 + 1)
        .read_to_end(&mut image)
        .map_err(|e| format!("inflate save: {e}"))?;
    if image.len() != size {
        return Err(format!(
            "inflated size {} does not match header {size}",
            image.len()
        ));
    }
    if image.len() < CRC_END + 4 {
        return Err(format!("save image is too small: {:#x} bytes", image.len()));
    }
    let actual = crc32(&image[CRC_START..CRC_END]);
    let stored = read_u32(&image, 0)?;
    let mirror = read_u32(&image, CRC_END)?;
    if stored != mirror {
        return Err(format!(
            "save checksum mismatch: computed {actual:08X}, header {stored:08X}, mirror {mirror:08X}"
        ));
    }
    if stored != actual {
        // The original game's autosave (slot 000) takes its CRC over the primary
        // buffer 0x2164280 but writes header fields +0x4C/+0x50/+0x54 into the
        // alternate buffer 0x21BA940 (builder 0x583D60), so its stored CRC never
        // matches the file. The game does not check it on load; encode() rewrites it.
        eprintln!(
            "warning: stored CRC {stored:08X} != computed {actual:08X} (normal for autosave slot 000)"
        );
    }
    Ok(Save { image, rotation })
}

pub fn encode(image: &[u8], rotation: u32) -> Result<Vec<u8>, String> {
    if rotation >= 32 || image.len() > u32::MAX as usize {
        return Err("invalid save encoding parameters".into());
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(image)
        .map_err(|e| format!("deflate save: {e}"))?;
    let mut compressed = encoder
        .finish()
        .map_err(|e| format!("finish deflate: {e}"))?;
    rc4(&key(rotation), &mut compressed);
    let mut blob = Vec::with_capacity(12 + compressed.len());
    blob.extend_from_slice(b"SAFH");
    blob.extend_from_slice(&(image.len() as u32).to_le_bytes());
    blob.extend_from_slice(&rotation.to_le_bytes());
    blob.extend_from_slice(&compressed);
    let check = decode(&blob)?;
    if check.image != image || check.rotation != rotation {
        return Err("encoded save failed decode-back verification".into());
    }
    Ok(blob)
}

pub fn repair_crc(image: &mut [u8]) -> Result<u32, String> {
    if image.len() < CRC_END + 4 {
        return Err("save image is too small".into());
    }
    let crc = crc32(&image[CRC_START..CRC_END]);
    image[0..4].copy_from_slice(&crc.to_le_bytes());
    image[CRC_END..CRC_END + 4].copy_from_slice(&crc.to_le_bytes());
    Ok(crc)
}

pub fn read_u32(image: &[u8], offset: usize) -> Result<u32, String> {
    let bytes = image
        .get(offset..offset + 4)
        .ok_or_else(|| format!("read past save image at {offset:#x}"))?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    crc ^ 0xFFFF_FFFF
}

fn key(rotation: u32) -> [u8; 16] {
    let mut rotated = [0u8; 31];
    for (index, byte) in rotated.iter_mut().enumerate() {
        *byte = TITLE[(index + rotation as usize) % TITLE.len()];
    }
    md5(&rotated)
}

fn rc4(key: &[u8], data: &mut [u8]) {
    let mut state = [0u8; 256];
    for (index, byte) in state.iter_mut().enumerate() {
        *byte = index as u8;
    }
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(state[i]).wrapping_add(key[i % key.len()]);
        state.swap(i, j as usize);
    }
    let mut i = 0u8;
    j = 0;
    for byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(state[i as usize]);
        state.swap(i as usize, j as usize);
        let index = state[i as usize].wrapping_add(state[j as usize]);
        *byte ^= state[index as usize];
    }
}

fn md5(data: &[u8]) -> [u8; 16] {
    const SHIFT: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_le_bytes());
    let mut state = [0x67452301u32, 0xEFCDAB89, 0x98BADCFE, 0x10325476];
    for chunk in padded.chunks_exact(64) {
        let mut words = [0u32; 16];
        for (word, bytes) in words.iter_mut().zip(chunk.chunks_exact(4)) {
            *word = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let next = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(K[i])
                    .wrapping_add(words[g])
                    .rotate_left(SHIFT[i]),
            );
            a = d;
            d = c;
            c = b;
            b = next;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut output = [0u8; 16];
    for (chunk, word) in output.chunks_exact_mut(4).zip(state) {
        chunk.copy_from_slice(&word.to_le_bytes());
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_vector() {
        assert_eq!(
            md5(b"abc"),
            [
                0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1,
                0x7f, 0x72,
            ]
        );
    }

    #[test]
    fn rc4_vector() {
        let mut data = *b"Plaintext";
        rc4(b"Key", &mut data);
        assert_eq!(data, [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
    }

    #[test]
    fn crc_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn save_roundtrip() {
        let mut image = vec![0u8; CRC_END + 4];
        image[0x200..0x202].copy_from_slice(&1660u16.to_le_bytes());
        image[0x1244..0x1248].copy_from_slice(&0x215u32.to_le_bytes());
        repair_crc(&mut image).unwrap();
        for rotation in [0, 1, 17, 31] {
            let blob = encode(&image, rotation).unwrap();
            let save = decode(&blob).unwrap();
            assert_eq!(save.image, image);
            assert_eq!(save.rotation, rotation);
        }
    }
}
