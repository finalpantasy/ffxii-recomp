//! Choosing functions: an explicit VA list, or rows of the hook-point catalog by kind.

pub fn parse_vas(s: &str) -> Result<Vec<u64>, String> {
    let mut out = Vec::new();
    for t in s.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()) {
        let h = t.trim_start_matches("0x").trim_start_matches("0X");
        out.push(u64::from_str_radix(h, 16).map_err(|_| format!("bad VA {t:?}"))?);
    }
    Ok(out)
}

/// VAs of catalog rows (`va<TAB>kind<TAB>...`) whose comma-separated kind column holds every
/// wanted token. The header row and unparsable rows are skipped. Sorted, no duplicates.
pub fn catalog(tsv: &str, kinds: &[String]) -> Vec<u64> {
    let mut out = Vec::new();
    for line in tsv.lines() {
        let mut c = line.split('\t');
        let (Some(va), Some(kind)) = (c.next(), c.next()) else { continue };
        let Ok(va) = u64::from_str_radix(va, 16) else { continue };
        let have: Vec<&str> = kind.split(',').collect();
        if kinds.iter().all(|k| have.contains(&k.as_str())) {
            out.push(va);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// `n` functions picked by a seeded shuffle (partial Fisher-Yates); the same seed picks the same set.
pub fn sample(vas: &[u64], n: usize, seed: u64) -> Vec<u64> {
    let mut v = vas.to_vec();
    let n = n.min(v.len());
    let mut s = seed ^ 0xA5A5_5A5A_1234_5678;
    for i in 0..n {
        let j = i + (splitmix(&mut s) % (v.len() - i) as u64) as usize;
        v.swap(i, j);
    }
    v.truncate(n);
    v.sort_unstable();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn va_list_forms() {
        assert_eq!(parse_vas("3D8E50, 0x2FEF30 7ef790").unwrap(), vec![0x3D8E50, 0x2FEF30, 0x7EF790]);
        assert!(parse_vas("3D8E50,zz").is_err());
        assert!(parse_vas("").unwrap().is_empty());
    }

    const TSV: &str = "va\tkind\tname\n00120000\tknown\t\n003D8E50\tentry,known\tx\n002FEF30\tentry\ty\n002FEF30\tentry\tdup\n00200000\tdispatch,entry\tz\nzz\tentry\n";

    #[test]
    fn catalog_filters_by_kind_tokens() {
        let e = catalog(TSV, &["entry".into()]);
        assert_eq!(e, vec![0x200000, 0x2FEF30, 0x3D8E50]);
        assert_eq!(catalog(TSV, &["entry".into(), "known".into()]), vec![0x3D8E50]);
        assert!(catalog(TSV, &["probe".into()]).is_empty());
    }

    #[test]
    fn sample_is_seeded_and_bounded() {
        let all: Vec<u64> = (0..100).collect();
        let a = sample(&all, 10, 7);
        assert_eq!(a, sample(&all, 10, 7));
        assert_ne!(a, sample(&all, 10, 8));
        assert_eq!(a.len(), 10);
        assert_eq!(sample(&all, 500, 1).len(), 100);
    }
}
