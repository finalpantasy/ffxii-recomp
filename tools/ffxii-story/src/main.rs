mod codec;

use std::io::Write;
use std::path::{Path, PathBuf};

use codec::{decode, encode, read_u32, repair_crc, Save};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Flag {
    offset: usize,
    width: usize,
    value: u32,
}

fn die(message: impl AsRef<str>) -> ! {
    eprintln!("ffxii-story: {}", message.as_ref());
    std::process::exit(2)
}

fn usage() -> ! {
    println!("ffxii-story inspect INPUT [--read OFFSET:WIDTH]...\n\
              ffxii-story set INPUT OUTPUT [--story N] [--map N] [--entrance N]\n\
              \x20               [--flag OFFSET:WIDTH:VALUE]... [--force]\n\
              Numbers are decimal, or hexadecimal with a 0x prefix. WIDTH is 1, 2, or 4.\n\
              Story is save+0x200 (u16), entrance +0x1240 (u32), map +0x1244 (u32).\n\
              --map also updates the load-list copy at +0x4C. --flag sets any script variable.\n\
              The input is never overwritten; OUTPUT is refused if it exists unless --force.\n\
              Example: ffxii-story set FFXII_029 FFXII_029.late --story 5150 --map 0x317 --entrance 0");
    std::process::exit(0);
}

fn number(text: &str) -> Result<u64, String> {
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hexadecimal number {text}"))
    } else {
        text.parse().map_err(|_| format!("invalid number {text}"))
    }
}

fn flag(text: &str, read_only: bool) -> Result<Flag, String> {
    let fields: Vec<&str> = text.split(':').collect();
    if fields.len() != if read_only { 2 } else { 3 } {
        return Err(format!("invalid flag specification {text}"));
    }
    let offset = number(fields[0])? as usize;
    let width = number(fields[1])? as usize;
    if !matches!(width, 1 | 2 | 4) {
        return Err(format!("invalid width {width} in {text}"));
    }
    let value = if read_only { 0 } else { number(fields[2])? };
    if width < 4 && value >= 1u64 << (width * 8) {
        return Err(format!("value does not fit width {width} in {text}"));
    }
    Ok(Flag {
        offset,
        width,
        value: value as u32,
    })
}

fn value(args: &[String], index: &mut usize) -> String {
    *index += 1;
    args.get(*index)
        .cloned()
        .unwrap_or_else(|| die(format!("{} needs a value", args[*index - 1])))
}

fn read_field(image: &[u8], field: &Flag) -> Result<u32, String> {
    let bytes = image
        .get(field.offset..field.offset + field.width)
        .ok_or_else(|| format!("read past save image at {:#x}", field.offset))?;
    Ok(match field.width {
        1 => bytes[0] as u32,
        2 => u16::from_le_bytes(bytes.try_into().unwrap()) as u32,
        4 => u32::from_le_bytes(bytes.try_into().unwrap()),
        _ => unreachable!(),
    })
}

fn write_field(image: &mut [u8], field: &Flag) -> Result<u32, String> {
    let old = read_field(image, field)?;
    let bytes = image
        .get_mut(field.offset..field.offset + field.width)
        .ok_or_else(|| format!("write past save image at {:#x}", field.offset))?;
    match field.width {
        1 => bytes[0] = field.value as u8,
        2 => bytes.copy_from_slice(&(field.value as u16).to_le_bytes()),
        4 => bytes.copy_from_slice(&field.value.to_le_bytes()),
        _ => unreachable!(),
    }
    Ok(old)
}

fn inspect(input: &Path, reads: &[Flag]) -> Result<(), String> {
    let blob = std::fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let save = decode(&blob)?;
    print_state(&save);
    for field in reads {
        println!(
            "{:#x}:{} = {}",
            field.offset,
            field.width,
            read_field(&save.image, field)?
        );
    }
    Ok(())
}

fn print_state(save: &Save) {
    let story = u16::from_le_bytes(save.image[0x200..0x202].try_into().unwrap());
    let entrance = read_u32(&save.image, 0x1240).unwrap();
    let map = read_u32(&save.image, 0x1244).unwrap();
    println!(
        "size={} rotation={} story={} ({story:#06X}) entrance={entrance} map={map:#X} crc={:08X}",
        save.image.len(),
        save.rotation,
        story,
        read_u32(&save.image, 0).unwrap()
    );
}

fn same_file(input: &Path, output: &Path) -> bool {
    if input == output {
        return true;
    }
    match (std::fs::canonicalize(input), std::fs::canonicalize(output)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn write_output(path: &Path, blob: &[u8], force: bool) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let mut file = options
        .open(path)
        .map_err(|e| format!("create {}: {e}", path.display()))?;
    file.write_all(blob)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    file.sync_all()
        .map_err(|e| format!("sync {}: {e}", path.display()))
}

fn set(
    input: &Path,
    output: &Path,
    story: Option<u64>,
    map: Option<u64>,
    entrance: Option<u64>,
    flags: &[Flag],
    force: bool,
) -> Result<(), String> {
    if same_file(input, output) {
        return Err("INPUT and OUTPUT must be different files".into());
    }
    if story.is_none() && map.is_none() && entrance.is_none() && flags.is_empty() {
        return Err("no changes requested".into());
    }
    if story.is_some_and(|v| v > u16::MAX as u64)
        || map.is_some_and(|v| v > u32::MAX as u64)
        || entrance.is_some_and(|v| v > u32::MAX as u64)
    {
        return Err("story, map, or entrance is out of range".into());
    }
    let blob = std::fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let mut save = decode(&blob)?;
    print_state(&save);
    let mut changes = Vec::new();
    if let Some(value) = story {
        changes.push(Flag {
            offset: 0x200,
            width: 2,
            value: value as u32,
        });
    }
    if let Some(value) = entrance {
        changes.push(Flag {
            offset: 0x1240,
            width: 4,
            value: value as u32,
        });
    }
    if let Some(value) = map {
        changes.push(Flag {
            offset: 0x1244,
            width: 4,
            value: value as u32,
        });
        changes.push(Flag {
            offset: 0x4C,
            width: 4,
            value: value as u32,
        });
    }
    changes.extend_from_slice(flags);
    for field in &changes {
        let old = write_field(&mut save.image, field)?;
        println!(
            "change {:#x}:{} {} -> {}",
            field.offset, field.width, old, field.value
        );
    }
    let crc = repair_crc(&mut save.image)?;
    let encoded = encode(&save.image, save.rotation)?;
    write_output(output, &encoded, force)?;
    println!(
        "wrote {} ({} bytes), CRC {crc:08X}",
        output.display(),
        encoded.len()
    );
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") || args.is_empty() {
        usage();
    }
    let command = args[0].as_str();
    if command == "inspect" {
        if args.len() < 2 {
            return Err("inspect needs INPUT".into());
        }
        let input = PathBuf::from(&args[1]);
        let mut reads = Vec::new();
        let mut index = 2;
        while index < args.len() {
            match args[index].as_str() {
                "--read" => reads.push(flag(&value(&args, &mut index), true)?),
                option => return Err(format!("unknown inspect option {option}")),
            }
            index += 1;
        }
        return inspect(&input, &reads);
    }
    if command != "set" || args.len() < 3 {
        return Err("expected inspect INPUT or set INPUT OUTPUT; use --help".into());
    }
    let input = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[2]);
    let mut story = None;
    let mut map = None;
    let mut entrance = None;
    let mut flags = Vec::new();
    let mut force = false;
    let mut index = 3;
    while index < args.len() {
        match args[index].as_str() {
            "--story" => story = Some(number(&value(&args, &mut index))?),
            "--map" => map = Some(number(&value(&args, &mut index))?),
            "--entrance" => entrance = Some(number(&value(&args, &mut index))?),
            "--flag" => flags.push(flag(&value(&args, &mut index), false)?),
            "--force" => force = true,
            option => return Err(format!("unknown set option {option}")),
        }
        index += 1;
    }
    set(&input, &output, story, map, entrance, &flags, force)
}

fn main() {
    if let Err(error) = run() {
        die(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_numbers_and_flags() {
        assert_eq!(number("5150").unwrap(), 5150);
        assert_eq!(number("0x141E").unwrap(), 5150);
        assert_eq!(
            flag("0xC40:1:2", false).unwrap(),
            Flag {
                offset: 0xC40,
                width: 1,
                value: 2
            }
        );
        assert!(flag("0x200:1:5150", false).is_err());
        assert!(flag("0x200:3:1", false).is_err());
    }
}
