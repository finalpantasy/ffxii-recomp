//! Parsing of `ffxii_c2_test` output (see `tests/c2_func_test.cpp`).
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Counts {
    pub va: u64,
    pub compared: u64,
    pub mismatches: u64,
    pub skipped_fault: u64,
    pub skipped_teb: u64,
    pub flag_diffs: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    pub va: u64,
    pub seed: u64,
    pub trial: u64,
    pub why: String,
    pub input_rcx: String,
}

#[derive(Debug, Default, Clone)]
pub struct Parsed {
    pub counts: Vec<Counts>,
    pub mismatches: Vec<Mismatch>,
    pub not_lifted: Vec<u64>,
    /// "PASSED" or "FAILED" line seen: the harness reached its end.
    pub finished: bool,
}

fn hex(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}

fn lead_num(s: &str) -> Option<u64> {
    let t = s.trim();
    let end = t.bytes().position(|b| !b.is_ascii_digit()).unwrap_or(t.len());
    t[..end].parse().ok()
}

pub fn parse(out: &str) -> Parsed {
    let mut p = Parsed::default();
    for line in out.lines() {
        let line = line.trim();
        if line == "PASSED" || line == "FAILED" {
            p.finished = true;
        } else if let Some(rest) = line.strip_prefix("MISMATCH ") {
            if let Some(m) = parse_mismatch(rest) {
                p.mismatches.push(m);
            }
        } else if let Some((head, rest)) = line.split_once(": ") {
            let Some(va) = hex(head) else { continue };
            if rest.trim() == "not a lifted entry" {
                p.not_lifted.push(va);
            } else if rest.contains("mismatches,") && rest.contains("compared,") {
                let n: Vec<u64> = rest.split(',').map(|x| lead_num(x).unwrap_or(0)).collect();
                if n.len() >= 5 {
                    p.counts.push(Counts {
                        va,
                        compared: n[0],
                        mismatches: n[1],
                        skipped_fault: n[2],
                        skipped_teb: n[3],
                        flag_diffs: n[4],
                    });
                }
            }
        }
    }
    p
}

/// `3D8E50 trial 7 (--seed 1 --trial 7): <why>; input rcx 1234`
fn parse_mismatch(rest: &str) -> Option<Mismatch> {
    let (va_s, r) = rest.split_once(" trial ")?;
    let va = hex(va_s.trim())?;
    let (_, r) = r.split_once("(--seed ")?;
    let (seed_s, r) = r.split_once(" --trial ")?;
    let (trial_s, r) = r.split_once("): ")?;
    let (why, rcx) = match r.rsplit_once("; input rcx ") {
        Some((w, c)) => (w, c),
        None => (r, ""),
    };
    Some(Mismatch {
        va,
        seed: seed_s.trim().parse().ok()?,
        trial: trial_s.trim().parse().ok()?,
        why: why.to_string(),
        input_rcx: rcx.trim().to_string(),
    })
}

pub fn counts_json(c: &Counts) -> Value {
    json!({"compared": c.compared, "mismatches": c.mismatches, "skipped_fault": c.skipped_fault,
           "skipped_teb": c.skipped_teb, "flag_diffs": c.flag_diffs})
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "lifted functions: 43288; SSE flags lazy (game default); seed 1\n\
        3D8E50: 3200 compared, 0 mismatches, 0 skipped (native fault or timeout), 0 skipped (TEB access), 0 with other arithmetic flags at return\n\
        2FEF30: 2994 compared, 2 mismatches, 206 skipped (native fault or timeout), 1 skipped (TEB access), 5 with other arithmetic flags at return\n\
        MISMATCH 2FEF30 trial 17 (--seed 9 --trial 17): rax lifted 5 native 6; input rcx 3100040\n\
        MISMATCH 2FEF30 trial 40 (--seed 9 --trial 40): memory at 3100000: lifted 01 native 02; input rcx 3100080\n\
        DEAD00: not a lifted entry\n\
        3D8E50: bench 10 lifted calls, 5 cycles, 0 cycles per call\n\
        FAILED\n";

    #[test]
    fn counts_mismatches_and_end() {
        let p = parse(SAMPLE);
        assert!(p.finished);
        assert_eq!(p.counts.len(), 2);
        assert_eq!(p.counts[1], Counts { va: 0x2FEF30, compared: 2994, mismatches: 2, skipped_fault: 206, skipped_teb: 1, flag_diffs: 5 });
        assert_eq!(p.mismatches.len(), 2);
        assert_eq!(p.mismatches[0], Mismatch { va: 0x2FEF30, seed: 9, trial: 17, why: "rax lifted 5 native 6".into(), input_rcx: "3100040".into() });
        assert_eq!(p.not_lifted, vec![0xDEAD00]);
    }

    #[test]
    fn truncated_output_is_unfinished() {
        let p = parse("3D8E50: 10 compared, 0 mismatches, 0 skipped (native fault or timeout), 0 skipped (TEB access), 0 with other arithmetic flags at return\n");
        assert!(!p.finished);
        assert_eq!(p.counts.len(), 1);
    }
}
