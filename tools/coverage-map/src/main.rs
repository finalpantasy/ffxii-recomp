use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Function {
    entry: u64,
    bytes: u64,
    chunks: u64,
    calls: Vec<u64>,
}

fn die(message: impl AsRef<str>) -> ! {
    eprintln!("coverage-map: {}", message.as_ref());
    std::process::exit(2)
}

fn hex(text: &str) -> Result<u64, String> {
    u64::from_str_radix(text.trim_start_matches("0x").trim_start_matches("0X"), 16)
        .map_err(|_| format!("invalid hexadecimal address {text}"))
}

fn functions(text: &str, traces: usize) -> Result<Vec<Function>, String> {
    let mut output = Vec::new();
    for (line_no, line) in text.lines().enumerate().skip(1) {
        let fields: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        if fields.len() < 3 {
            return Err(format!("functions line {} has too few fields", line_no + 1));
        }
        let entry = hex(fields[0])?;
        let min = hex(fields[1])?;
        let max = hex(fields[2])?;
        if max < min {
            return Err(format!("function {entry:08X} has max < min"));
        }
        output.push(Function {
            entry,
            bytes: max - min + 1,
            chunks: fields.get(3).and_then(|v| v.parse().ok()).unwrap_or(1),
            calls: vec![0; traces],
        });
    }
    Ok(output)
}

fn apply_trace(
    functions: &mut [Function],
    index: &HashMap<u64, usize>,
    text: &str,
    run: usize,
) -> Result<u64, String> {
    let mut unknown = 0;
    for (line_no, line) in text.lines().enumerate().skip(1) {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let (entry, calls) = line
            .split_once('\t')
            .ok_or_else(|| format!("trace line {} is not TSV", line_no + 1))?;
        let entry = hex(entry)?;
        let calls: u64 = calls
            .parse()
            .map_err(|_| format!("invalid call count {calls}"))?;
        if let Some(&row) = index.get(&entry) {
            functions[row].calls[run] = calls;
        } else {
            unknown += 1;
        }
    }
    Ok(unknown)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut functions_path = None;
    let mut out = None;
    let mut zeros = false;
    let mut traces = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--functions" => {
                index += 1;
                functions_path = Some(PathBuf::from(
                    args.get(index).ok_or("--functions needs a value")?,
                ));
            }
            "--out" => {
                index += 1;
                out = Some(PathBuf::from(args.get(index).ok_or("--out needs a value")?));
            }
            "--zeros" => zeros = true,
            "-h" | "--help" => {
                println!(
                    "coverage-map --functions functions.tsv --out report.tsv [--zeros] TRACE...\n\
                          Every TRACE has entry<TAB>calls rows. Omitting a row means zero calls.\n\
                          --zeros writes only functions with zero calls in every trace."
                );
                return Ok(());
            }
            path => traces.push(PathBuf::from(path)),
        }
        index += 1;
    }
    let functions_path = functions_path.ok_or("--functions is required")?;
    let out = out.ok_or("--out is required")?;
    if traces.is_empty() {
        return Err("at least one TRACE is required".into());
    }
    let function_text = std::fs::read_to_string(&functions_path)
        .map_err(|e| format!("read {}: {e}", functions_path.display()))?;
    let mut functions = functions(&function_text, traces.len())?;
    let index: HashMap<u64, usize> = functions
        .iter()
        .enumerate()
        .map(|(i, f)| (f.entry, i))
        .collect();
    let mut unknown = 0;
    for (run, path) in traces.iter().enumerate() {
        let text =
            std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        unknown += apply_trace(&mut functions, &index, &text, run)?;
    }
    let mut order: Vec<usize> = (0..functions.len()).collect();
    order.sort_by_key(|&i| {
        std::cmp::Reverse((
            functions[i].chunks == 1,
            functions[i].bytes,
            functions[i].entry,
        ))
    });
    let mut report = String::from("entry\tspan\tchunks\ttotal");
    for run in 0..traces.len() {
        let _ = write!(report, "\trun_{}", run + 1);
    }
    report.push('\n');
    let mut union_reached = 0;
    let mut zero_bytes = 0;
    for i in order {
        let function = &functions[i];
        let total: u64 = function.calls.iter().sum();
        if total > 0 {
            union_reached += 1;
        } else {
            zero_bytes += function.bytes;
        }
        if zeros && total > 0 {
            continue;
        }
        let _ = write!(
            report,
            "{:08X}\t{}\t{}\t{}",
            function.entry, function.bytes, function.chunks, total
        );
        for calls in &function.calls {
            let _ = write!(report, "\t{}", calls);
        }
        report.push('\n');
    }
    std::fs::write(&out, report).map_err(|e| format!("write {}: {e}", out.display()))?;
    eprintln!(
        "{} functions, {} traces, {} reached in union, {} zero ({} bytes), {} unknown trace rows; wrote {}",
        functions.len(), traces.len(), union_reached, functions.len() - union_reached, zero_bytes,
        unknown, out.display()
    );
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
    fn parses_functions_and_merges_traces() {
        let text = "entry\tmin\tmax\tchunks\n00121000\t00121000\t00121027\t1\n00200000\t00200000\t0020000F\t2\n";
        let mut functions = functions(text, 2).unwrap();
        assert_eq!(functions[0].bytes, 40);
        assert_eq!(functions[1].chunks, 2);
        let index = functions
            .iter()
            .enumerate()
            .map(|(i, f)| (f.entry, i))
            .collect();
        assert_eq!(
            apply_trace(&mut functions, &index, "entry\tcalls\n00121000\t7\n", 0).unwrap(),
            0
        );
        assert_eq!(
            apply_trace(&mut functions, &index, "entry\tcalls\n00121000\t9\n", 1).unwrap(),
            0
        );
        assert_eq!(functions[0].calls, [7, 9]);
        assert_eq!(functions[1].calls, [0, 0]);
    }
}
