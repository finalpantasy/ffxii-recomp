use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
struct Range {
    min: u64,
    max: u64,
}

fn die(message: impl AsRef<str>) -> ! {
    eprintln!("lift-route-audit: {}", message.as_ref());
    std::process::exit(2)
}

fn hex(text: &str) -> Result<u64, String> {
    u64::from_str_radix(text.trim_start_matches("0x").trim_start_matches("0X"), 16)
        .map_err(|_| format!("invalid hexadecimal number {text}"))
}

fn instruction(line: &str) -> Option<(u64, &str)> {
    let line = line.trim_start();
    let (address, rest) = line.split_once(':')?;
    if address.is_empty() || !address.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mnemonic = rest.split_whitespace().next()?;
    Some((u64::from_str_radix(address, 16).ok()?, mnemonic))
}

fn comment_va(line: &str) -> Option<u64> {
    let at = line.find("// ")? + 3;
    let text = line.get(at..at + 8)?;
    if text.bytes().all(|b| b.is_ascii_hexdigit()) {
        hex(text).ok()
    } else {
        None
    }
}

fn unimplemented_va(line: &str) -> Option<u64> {
    let at = line.find("Unimplemented(c, 0x")? + "Unimplemented(c, 0x".len();
    let end = line.get(at..)?.find('u')? + at;
    hex(&line[at..end]).ok()
}

fn ranges(text: &str) -> Result<(Vec<Range>, usize, usize), String> {
    let mut input = Vec::new();
    let mut multi = 0;
    for (line_no, line) in text.lines().enumerate().skip(1) {
        let fields: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        if fields.len() < 4 {
            return Err(format!("functions line {} has too few fields", line_no + 1));
        }
        let min = hex(fields[1])?;
        let max = hex(fields[2])?;
        if max < min {
            return Err(format!("range with max < min at line {}", line_no + 1));
        }
        if fields[3] != "1" {
            multi += 1;
        }
        input.push(Range { min, max });
    }
    input.sort_by_key(|r| (r.min, r.max));
    let mut merged: Vec<Range> = Vec::new();
    for range in input {
        if let Some(last) = merged.last_mut() {
            if range.min <= last.max.saturating_add(1) {
                last.max = last.max.max(range.max);
                continue;
            }
        }
        merged.push(range);
    }
    Ok((merged, text.lines().count().saturating_sub(1), multi))
}

fn contains(ranges: &[Range], va: u64) -> bool {
    let index = match ranges.binary_search_by_key(&va, |r| r.min) {
        Ok(i) => i,
        Err(0) => return false,
        Err(i) => i - 1,
    };
    va <= ranges[index].max
}

fn generated(
    path: &Path,
    emitted: &mut HashSet<u64>,
    known_entries: &HashSet<u64>,
    traps: &mut HashSet<u64>,
    discovered_traps: &mut HashSet<u64>,
) -> Result<u64, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut lines = 0;
    let mut known_function = false;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| format!("read {}: {e}", path.display()))?;
        lines += 1;
        if let Some(at) = line.find("void f_") {
            let start = at + 7;
            known_function = line
                .get(start..start + 8)
                .and_then(|name| hex(name).ok())
                .is_some_and(|entry| known_entries.contains(&entry));
        }
        if let Some(va) = comment_va(&line) {
            emitted.insert(va);
        }
        if let Some(va) = unimplemented_va(&line) {
            if known_function {
                traps.insert(va);
            } else {
                discovered_traps.insert(va);
            }
        }
    }
    Ok(lines)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut functions_path = None;
    let mut asm_path = None;
    let mut generated_dir = None;
    let mut out = None;
    let mut index = 0;
    while index < args.len() {
        let value = |i: usize| {
            args.get(i)
                .map(String::as_str)
                .ok_or("missing option value")
        };
        match args[index].as_str() {
            "--functions" => {
                index += 1;
                functions_path = Some(PathBuf::from(value(index)?));
            }
            "--asm" => {
                index += 1;
                asm_path = Some(PathBuf::from(value(index)?));
            }
            "--generated" => {
                index += 1;
                generated_dir = Some(PathBuf::from(value(index)?));
            }
            "--out" => {
                index += 1;
                out = Some(PathBuf::from(value(index)?));
            }
            "-h" | "--help" => {
                println!("lift-route-audit --functions functions.tsv --asm tza.asm --generated generated/full --out report.txt");
                return Ok(());
            }
            option => return Err(format!("unknown option {option}")),
        }
        index += 1;
    }
    let functions_path = functions_path.ok_or("--functions is required")?;
    let asm_path = asm_path.ok_or("--asm is required")?;
    let generated_dir = generated_dir.ok_or("--generated is required")?;
    let out = out.ok_or("--out is required")?;
    let function_text = std::fs::read_to_string(&functions_path)
        .map_err(|e| format!("read {}: {e}", functions_path.display()))?;
    let (known_ranges, function_count, multi_chunk) = ranges(&function_text)?;
    let known_entries: HashSet<u64> = function_text
        .lines()
        .skip(1)
        .filter_map(|line| line.split('\t').next().and_then(|entry| hex(entry).ok()))
        .collect();
    let mut emitted = HashSet::new();
    let mut traps = HashSet::new();
    let mut discovered_traps = HashSet::new();
    let mut generated_files = 0;
    let mut generated_lines = 0;
    for entry in std::fs::read_dir(&generated_dir)
        .map_err(|e| format!("read {}: {e}", generated_dir.display()))?
    {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with("gen_") && name.ends_with(".cpp") {
            generated_lines += generated(
                &path,
                &mut emitted,
                &known_entries,
                &mut traps,
                &mut discovered_traps,
            )?;
            generated_files += 1;
        }
    }
    if generated_files == 0 {
        return Err("no generated gen_*.cpp files found".into());
    }
    let asm = File::open(&asm_path).map_err(|e| format!("open {}: {e}", asm_path.display()))?;
    let mut known_instructions = 0;
    let mut missing = 0;
    let mut trapping = 0;
    let mut missing_by_mnemonic: BTreeMap<String, usize> = BTreeMap::new();
    let mut trap_by_mnemonic: BTreeMap<String, usize> = BTreeMap::new();
    let mut details = String::from("status\taddress\tmnemonic\n");
    for line in BufReader::new(asm).lines() {
        let line = line.map_err(|e| format!("read asm: {e}"))?;
        if let Some((va, mnemonic)) = instruction(&line) {
            if !contains(&known_ranges, va) {
                continue;
            }
            known_instructions += 1;
            if !emitted.contains(&va) {
                missing += 1;
                *missing_by_mnemonic.entry(mnemonic.to_string()).or_default() += 1;
                let _ = writeln!(details, "missing\t{va:08X}\t{mnemonic}");
            }
            if traps.contains(&va) {
                trapping += 1;
                *trap_by_mnemonic.entry(mnemonic.to_string()).or_default() += 1;
                let _ = writeln!(details, "unimplemented\t{va:08X}\t{mnemonic}");
            }
        }
    }
    let mut report = format!(
        "known_functions\t{function_count}\n\
         multi_chunk_functions\t{multi_chunk}\n\
         merged_known_ranges\t{}\n\
         generated_files\t{generated_files}\n\
         generated_lines\t{generated_lines}\n\
         known_instruction_sites\t{known_instructions}\n\
         missing_emitted_sites\t{missing}\n\
         unimplemented_known_sites\t{trapping}\n\
         unimplemented_discovered_only_sites\t{}\n",
        known_ranges.len(),
        discovered_traps.len()
    );
    let _ = write!(report, "\nmissing_by_mnemonic\n");
    for (name, count) in missing_by_mnemonic {
        let _ = writeln!(report, "{name}\t{count}");
    }
    let _ = write!(report, "\nunimplemented_by_mnemonic\n");
    for (name, count) in trap_by_mnemonic {
        let _ = writeln!(report, "{name}\t{count}");
    }
    report.push_str("\nMulti-chunk function maps are bounding ranges, not exact chunks; the audit cannot distinguish gaps inside those ranges. Semantic equality is covered separately by the instruction oracles, not by this route check.\n\n");
    report.push_str(&details);
    std::fs::write(&out, report).map_err(|e| format!("write {}: {e}", out.display()))?;
    eprintln!(
        "{known_instructions} known instruction sites, {missing} missing, {trapping} unimplemented; wrote {}",
        out.display()
    );
    if missing != 0 || trapping != 0 {
        std::process::exit(1);
    }
    Ok(())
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
    fn parses_disassembly_and_generated_sites() {
        assert_eq!(
            instruction("  1e2af0:\tmov\trax, rsp"),
            Some((0x1E2AF0, "mov"))
        );
        assert_eq!(instruction("section .text"), None);
        assert_eq!(
            comment_va("  { // 0020F9E0 cvttss2si rax, xmm0"),
            Some(0x20F9E0)
        );
        assert_eq!(
            unimplemented_va("::recomp::Unimplemented(c, 0x34726Fu, \"cli\");"),
            Some(0x34726F)
        );
    }

    #[test]
    fn merges_ranges_and_checks_membership() {
        let (r, functions, multi) =
            ranges("entry\tmin\tmax\tchunks\n1\t10\t1F\t1\n2\t18\t2F\t2\n").unwrap();
        assert_eq!((functions, multi, r.len()), (2, 1, 1));
        assert!(contains(&r, 0x18));
        assert!(!contains(&r, 0x30));
    }
}
