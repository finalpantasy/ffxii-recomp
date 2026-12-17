//! Known-differences file: lines of `VA|*  [| substring of the mismatch text]  # comment`.
//! A mismatch is known when some line has its VA (or `*`) and, if given, the substring occurs in
//! the mismatch text. A harness crash is matched against the text `crash`.

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub va: Option<u64>,
    pub needle: String,
    pub comment: String,
}

pub const BUILTIN: &str = include_str!("../known-differences.txt");

pub fn parse(text: &str) -> Result<Vec<Rule>, String> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let (body, comment) = match raw.split_once('#') {
            Some((b, c)) => (b.trim(), c.trim().to_string()),
            None => (raw.trim(), String::new()),
        };
        if body.is_empty() {
            continue;
        }
        let mut parts = body.splitn(2, '|');
        let v = parts.next().unwrap_or("").trim();
        let needle = parts.next().unwrap_or("").trim().to_string();
        let va = if v == "*" {
            None
        } else {
            Some(u64::from_str_radix(v.trim_start_matches("0x"), 16).map_err(|_| format!("known line {}: bad VA {v:?}", i + 1))?)
        };
        out.push(Rule { va, needle, comment });
    }
    Ok(out)
}

pub fn find<'a>(rules: &'a [Rule], va: u64, why: &str) -> Option<&'a Rule> {
    rules.iter().find(|r| r.va.map_or(true, |v| v == va) && (r.needle.is_empty() || why.contains(&r.needle)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_va_wildcard_and_substring() {
        let r = parse("# header\n16F080  # cpuid\n7EF790 | xmm1 # rsqrtps\n* | mxcsr\n").unwrap();
        assert_eq!(r.len(), 3);
        assert!(find(&r, 0x16F080, "rax lifted 1 native 2").is_some());
        assert!(find(&r, 0x7EF790, "xmm1 lifted ..").is_some());
        assert!(find(&r, 0x7EF790, "rax lifted").is_none());
        assert!(find(&r, 0x123, "mxcsr lifted 1 native 2").is_some());
        assert!(find(&r, 0x123, "rax").is_none());
        assert_eq!(find(&r, 0x16F080, "x").unwrap().comment, "cpuid");
    }

    #[test]
    fn bad_va_is_an_error_and_builtin_parses() {
        assert!(parse("zz\n").is_err());
        assert!(!parse(BUILTIN).unwrap().is_empty());
    }
}
