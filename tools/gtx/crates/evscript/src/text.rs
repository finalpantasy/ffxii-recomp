//! Game text (EBP2 text section strings) as readable text, for inline display only.
//! Glyph table from `analysis/formats/text.md`; bytes without a plain glyph print as `{XX}`.
pub fn glyph(b: u8) -> Option<char> {
    Some(match b {
        0x04 => ' ',
        0x20..=0x39 => (b'A' + (b - 0x20)) as char,
        0x3A..=0x53 => (b'a' + (b - 0x3A)) as char,
        0x85..=0x8E => (b'0' + (b - 0x85)) as char,
        0x93 => '¡',
        0x94 => '¿',
        0x97 => '~',
        0x98 => '`',
        0x99 => '!',
        0x9A => '?',
        0x9B => '@',
        0x9C => '#',
        0x9D => '$',
        0x9E => '%',
        0x9F => '^',
        0xA0 => '&',
        0xA1 => '*',
        0xA2 => '/',
        0xA3 => '_',
        0xA4 => '+',
        0xA5 => '-',
        0xA6 => '=',
        0xA7 => ',',
        0xA8 => '.',
        0xA9 => ';',
        0xAA => ':',
        0xAB => '\\',
        0xAC => '\'',
        0xAD => '"',
        0xAE => '(',
        0xAF => ')',
        0xB0 => '[',
        0xB1 => ']',
        0xB2 => '<',
        0xB3 => '>',
        _ => return None,
    })
}

/// Decode one string. Control sequences collapse to `{..}`; a leading dialog preamble is dropped.
pub fn decode(b: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == 0x02 {
            out.push_str("\\n");
        } else if c == 0x03 {
            out.push_str("{page}");
        } else if c == 0x0E {
            out.push_str(&format!("{{0E{}}}", hex(&b[i + 1..(i + 6).min(b.len())])));
            i += 5;
        } else if c == 0x0F {
            let mut j = i + 1;
            if j < b.len() {
                j += 1;
            }
            while j < b.len() && b[j] >= 0x80 && j - i < 6 {
                j += 1;
            }
            out.push_str(&format!("{{0F{}}}", hex(&b[i + 1..j])));
            i = j - 1;
        } else if let Some(g) = glyph(c) {
            out.push(g);
        } else {
            out.push_str(&format!("{{{c:02X}}}"));
        }
        i += 1;
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!(" {x:02X}")).collect()
}
