//! gtx hooks-audit: checks a hook list against the hook point catalog.
//!
//! Hook list sources (one of): `--live [--port N]` (dev port request `hooks`), or `--hooks FILE`
//! holding the dev port text (`VA order via owner how` per line) or JSON (see README).
//! Catalog: `--catalog FILE` (default `<root>/analysis/maps/hookpoints.tsv`). Parity doc:
//! `--parity FILE` (default `<root>/analysis/parity-open-sites.md`). Root: `--root DIR`,
//! `FFXII_REPO_ROOT`, the nearest parent holding `analysis/maps/hookpoints.tsv`, or the adapter's `root`.
use gtx_core::{flag, opt, usage, Game, Report};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Hook {
    /// Address (FFXII) when the hook has one.
    pub va: Option<u32>,
    /// Target key: `0xVA` text for address hooks, or a free name (Spira/GAW).
    pub target: String,
    pub owner: String,
    pub via: String,
    pub how: String,
    pub order: i64,
}

#[derive(Debug, Clone, Default)]
pub struct CatRow {
    pub kinds: Vec<String>,
    pub name: String,
    pub function: Option<u32>,
    pub xmm_clean: Option<bool>,
}

pub fn parse_va(s: &str) -> Option<u32> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    if t.is_empty() || t.len() > 8 {
        return None;
    }
    u32::from_str_radix(t, 16).ok()
}

fn mk(va: Option<u32>, target: &str, owner: &str, via: &str, how: &str, order: i64) -> Hook {
    let target = match va {
        Some(v) => format!("0x{v:X}"),
        None => target.to_string(),
    };
    Hook { va, target, owner: owner.into(), via: via.into(), how: how.into(), order }
}

/// Dev port text: `VA order via owner how`.
pub fn parse_text(t: &str) -> Vec<Hook> {
    let mut v = vec![];
    for l in t.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() < 5 {
            continue;
        }
        let Some(va) = parse_va(w[0]) else { continue };
        v.push(mk(Some(va), "", w[3], w[2], w[4], w[1].parse().unwrap_or(0)));
    }
    v
}

/// JSON: `[ {...} ]` or `{"hooks": [ {...} ]}`. Entry: `va` (hex string or number) and/or
/// `target` (string); `owner`, `via`, `how`, `order` optional.
pub fn parse_json(t: &str) -> Result<Vec<Hook>, String> {
    let v: Value = serde_json::from_str(t).map_err(|e| e.to_string())?;
    let arr = if v.is_array() { &v } else { &v["hooks"] };
    let arr = arr.as_array().ok_or("expected an array or {\"hooks\": [...]}")?;
    let mut out = vec![];
    for (i, h) in arr.iter().enumerate() {
        let va = match &h["va"] {
            Value::String(s) => Some(parse_va(s).ok_or(format!("hook {i}: bad va {s:?}"))?),
            Value::Number(n) => n.as_u64().map(|x| x as u32),
            _ => None,
        };
        let target = h["target"].as_str().unwrap_or("");
        if va.is_none() && target.is_empty() {
            return Err(format!("hook {i}: needs va or target"));
        }
        let s = |k: &str, d: &str| h[k].as_str().unwrap_or(d).to_string();
        out.push(mk(va, target, &s("owner", "?"), &s("via", "?"), &s("how", "?"), h["order"].as_i64().unwrap_or(0)));
    }
    Ok(out)
}

pub fn parse_hooks(t: &str) -> Result<Vec<Hook>, String> {
    let s = t.trim_start();
    if s.starts_with('{') || s.starts_with('[') {
        parse_json(t)
    } else {
        Ok(parse_text(t))
    }
}

/// Catalog TSV: `va kind name function probe xmm_clean calls notes sources`.
pub fn parse_catalog(t: &str) -> BTreeMap<u32, CatRow> {
    let mut m = BTreeMap::new();
    for l in t.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 6 {
            continue;
        }
        let Some(va) = parse_va(f[0]) else { continue };
        m.insert(
            va,
            CatRow {
                kinds: f[1].split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
                name: f[2].split('|').next().unwrap_or("").to_string(),
                function: parse_va(f[3]),
                xmm_clean: match f[5] {
                    "yes" => Some(true),
                    "no" => Some(false),
                    _ => None,
                },
            },
        );
    }
    m
}

/// VAs named in the parity doc's tables, with the verdict text of their row. Two table shapes:
/// `Site | Function | branch | Verdict` (addresses in the first two cells, verdict last) and
/// `Site | Verdict | Evidence` (address in the first cell).
pub fn parse_parity(t: &str) -> BTreeMap<u32, String> {
    let mut m = BTreeMap::new();
    for l in t.lines() {
        if !l.starts_with('|') || l.contains("---") {
            continue;
        }
        let cells: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 3 {
            continue;
        }
        let (addr_cells, verdict) = if cells.len() >= 4 { (&cells[..2], cells[cells.len() - 1]) } else { (&cells[..1], cells[1]) };
        for c in addr_cells {
            for tok in c.split(|ch: char| !ch.is_ascii_alphanumeric()) {
                if let Some(h) = tok.strip_prefix("0x") {
                    if (5..=6).contains(&h.len()) {
                        if let Some(va) = parse_va(h) {
                            m.entry(va).or_insert_with(|| verdict.to_string());
                        }
                    }
                }
            }
        }
    }
    m
}

pub struct Inputs<'a> {
    pub hooks: &'a [Hook],
    pub catalog: Option<&'a BTreeMap<u32, CatRow>>,
    pub parity: Option<&'a BTreeMap<u32, String>>,
}

pub fn audit(inp: &Inputs, r: &mut Report) {
    let mut by_target: BTreeMap<&str, Vec<&Hook>> = BTreeMap::new();
    for h in inp.hooks {
        by_target.entry(&h.target).or_default().push(h);
    }
    let (mut clean_hits, mut missing, mut shared, mut parity_hits) = (0, 0, 0, 0);
    for h in inp.hooks {
        let Some(va) = h.va else { continue };
        let ctx = || json!({"va": h.target, "owner": h.owner, "via": h.via, "how": h.how});
        if let Some(cat) = inp.catalog {
            // The function the hook's address belongs to (itself, or the catalog's `function`).
            let row = cat.get(&va);
            let func = row.and_then(|c| c.function).unwrap_or(va);
            let fclean = cat.get(&func).and_then(|c| c.xmm_clean).or(row.and_then(|c| c.xmm_clean));
            match row {
                None => {
                    missing += 1;
                    r.finding("not-in-catalog", format!("{} (owner {}) is not a catalog address", h.target, h.owner), ctx());
                }
                Some(c) => {
                    if fclean == Some(true) {
                        clean_hits += 1;
                        r.finding(
                            "xmm-clean",
                            format!("{} ({}, owner {}) hooks XMM-clean function {:#X}: turns the XMM-clean call fast path off everywhere", h.target, c.name, h.owner, func),
                            ctx(),
                        );
                    }
                }
            }
        }
        if let Some(p) = inp.parity {
            let func = inp.catalog.and_then(|c| c.get(&va)).and_then(|c| c.function);
            let hit = p.get(&va).map(|v| (va, v)).or_else(|| func.and_then(|f| p.get(&f).map(|v| (f, v))));
            if let Some((at, verdict)) = hit {
                parity_hits += 1;
                r.finding(
                    "parity-site",
                    format!("{} (owner {}) is on parity site/function {:#X} (parity doc verdict: {})", h.target, h.owner, at, verdict),
                    ctx(),
                );
            }
        }
    }
    for (t, hs) in &by_target {
        let owners: BTreeSet<&str> = hs.iter().map(|h| h.owner.as_str()).collect();
        if owners.len() > 1 {
            shared += 1;
            let mut hs2 = hs.clone();
            hs2.sort_by_key(|h| h.order);
            r.finding(
                "shared-point",
                format!("{t} is hooked by {} owners: {}", owners.len(), hs2.iter().map(|h| h.owner.as_str()).collect::<Vec<_>>().join(", ")),
                json!({"target": t, "hooks": hs2.iter().map(|h| json!({"owner": h.owner, "via": h.via, "how": h.how, "order": h.order})).collect::<Vec<_>>()}),
            );
        }
    }
    r.summary = json!({
        "hooks": inp.hooks.len(), "points": by_target.len(),
        "catalog_rows": inp.catalog.map(|c| c.len()), "parity_addresses": inp.parity.map(|p| p.len()),
        "xmm_clean": clean_hits, "not_in_catalog": missing, "shared_points": shared, "parity_sites": parity_hits,
    });
}

fn find_root(args: &[String], game: &Game) -> Option<PathBuf> {
    if let Some(r) = opt(args, "--root") {
        return Some(r.into());
    }
    if let Ok(r) = std::env::var("FFXII_REPO_ROOT") {
        return Some(r.into());
    }
    if let Ok(c) = std::env::current_dir() {
        let mut p: Option<&Path> = Some(&c);
        while let Some(d) = p {
            if d.join("analysis/maps/hookpoints.tsv").exists() {
                return Some(d.to_path_buf());
            }
            p = d.parent();
        }
    }
    game.root.clone().filter(|r| r.join("analysis/maps").exists())
}

/// Dev port: request `hooks`, reply `ok N\n<body>`.
pub fn fetch_live(port: u16) -> Result<String, String> {
    let s = std::net::TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("dev port {port}: {e}"))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).ok();
    let mut w = s.try_clone().map_err(|e| e.to_string())?;
    let mut r = BufReader::new(s);
    w.write_all(b"hooks\n").map_err(|e| e.to_string())?;
    let mut head = String::new();
    r.read_line(&mut head).map_err(|e| e.to_string())?;
    let (status, n) = head.trim_end().split_once(' ').ok_or_else(|| format!("bad reply {head:?}"))?;
    let n: usize = n.parse().map_err(|_| format!("bad reply {head:?}"))?;
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    if status == "ok" {
        Ok(text)
    } else {
        Err(text)
    }
}

const USAGE: &str = "(--live [--port N] | --hooks FILE) [--catalog TSV] [--parity MD] [--root DIR] [--game FILE.json] [--no-parity] [--only KIND,..]";

pub fn run(args: &[String]) -> i32 {
    let game = match Game::load(args) {
        Ok(g) => g,
        Err(e) => return usage("hooks-audit", &e),
    };
    let text = if flag(args, "--live") {
        let port = opt(args, "--port").and_then(|p| p.parse().ok()).or_else(|| std::env::var("FFXII_DEVPORT").ok().and_then(|p| p.parse().ok())).unwrap_or(7750);
        match fetch_live(port) {
            Ok(t) => t,
            Err(e) => return usage("hooks-audit", &e),
        }
    } else if let Some(p) = opt(args, "--hooks") {
        match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) => return usage("hooks-audit", &format!("{p}: {e}")),
        }
    } else {
        return usage("hooks-audit", USAGE);
    };
    let text = if text.trim() == "no hooks" { String::new() } else { text };
    let hooks = match parse_hooks(&text) {
        Ok(h) => h,
        Err(e) => return usage("hooks-audit", &format!("hook list: {e}")),
    };
    let root = find_root(args, &game);
    let cat_path = opt(args, "--catalog").map(PathBuf::from).or_else(|| root.as_ref().map(|r| r.join(game.get("hookpoints").unwrap_or("analysis/maps/hookpoints.tsv"))));
    let catalog = match cat_path.as_ref().map(std::fs::read_to_string) {
        Some(Ok(t)) => Some(parse_catalog(&t)),
        Some(Err(e)) => {
            if opt(args, "--catalog").is_some() {
                return usage("hooks-audit", &format!("catalog: {e}"));
            }
            eprintln!("hooks-audit: no catalog ({e}); catalog checks skipped");
            None
        }
        None => {
            eprintln!("hooks-audit: no catalog found; catalog checks skipped");
            None
        }
    };
    let parity = if flag(args, "--no-parity") {
        None
    } else {
        let p = opt(args, "--parity").map(PathBuf::from).or_else(|| root.as_ref().map(|r| r.join("analysis/parity-open-sites.md")));
        match p.as_ref().map(std::fs::read_to_string) {
            Some(Ok(t)) => Some(parse_parity(&t)),
            Some(Err(e)) if opt(args, "--parity").is_some() => return usage("hooks-audit", &format!("parity: {e}")),
            _ => None,
        }
    };
    let mut r = Report::new("hooks-audit");
    audit(&Inputs { hooks: &hooks, catalog: catalog.as_ref(), parity: parity.as_ref() }, &mut r);
    if let Some(only) = opt(args, "--only") {
        let keep: Vec<&str> = only.split(',').collect();
        r.findings.retain(|f| keep.contains(&f["kind"].as_str().unwrap_or("")));
    }
    r.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat() -> BTreeMap<u32, CatRow> {
        parse_catalog(
            "va\tkind\tname\tfunction\tprobe\txmm_clean\tcalls\tnotes\tsources\n\
             00200000\tentry\tclean_fn\t00200000\t\tyes\t\t\tx\n\
             00200010\tentry\tdirty_fn\t00200010\t\tno\t\t\tx\n\
             00200020\tprobe\tmid\t00200000\tyes\t\t\t\tx\n\
             00300000\tentry\tpar_fn\t00300000\t\tno\t\t\tx\n",
        )
    }

    const LIVE: &str = "00200000 0 luau modA entry\n00200010 0 native modA direct\n00200010 1 wasm modB dispatch\n00999999 0 luau modC entry\n00200020 0 native modA direct\n00300000 0 luau modA entry\n";

    #[test]
    fn parses_text_and_json() {
        let h = parse_text(LIVE);
        assert_eq!(h.len(), 6);
        assert_eq!(h[2].owner, "modB");
        assert_eq!(h[2].order, 1);
        let j = parse_hooks(r#"{"hooks":[{"va":"0x200000","owner":"a"},{"target":"on_hit","owner":"b"}]}"#).unwrap();
        assert_eq!(j[0].target, "0x200000");
        assert_eq!(j[1].va, None);
        assert!(parse_hooks(r#"[{"owner":"x"}]"#).is_err());
        assert!(parse_hooks("[1").is_err());
    }

    #[test]
    fn parity_table_both_shapes() {
        let p = parse_parity(
            "| Site | Function | b | Verdict |\n|---|---|---|---|\n| 0x3E286C, 0x3E2948 | 0x3E2810, 0x3E28F0 (ramp) | x | fixed |\n\
             | Site | Verdict | Evidence |\n|---|---|---|\n| 0x300000 | OK | read |\n",
        );
        assert_eq!(p.get(&0x3E286C).map(String::as_str), Some("fixed"));
        assert_eq!(p.get(&0x3E28F0).map(String::as_str), Some("fixed"));
        assert_eq!(p.get(&0x300000).map(String::as_str), Some("OK"));
    }

    #[test]
    fn audit_finds_each_kind() {
        let hooks = parse_text(LIVE);
        let c = cat();
        let par = parse_parity("| Site | Verdict | Evidence |\n|---|---|---|\n| 0x300000 | OK | read |\n");
        let mut r = Report::new("hooks-audit");
        audit(&Inputs { hooks: &hooks, catalog: Some(&c), parity: Some(&par) }, &mut r);
        let kinds = |k: &str| r.findings.iter().filter(|f| f["kind"] == k).count();
        // The hook at 0x200000 and the probe 0x200020 inside the same clean function.
        assert_eq!(kinds("xmm-clean"), 2);
        assert_eq!(kinds("not-in-catalog"), 1);
        assert_eq!(kinds("shared-point"), 1);
        assert_eq!(kinds("parity-site"), 1);
        assert_eq!(r.summary["hooks"], 6);
    }

    #[test]
    fn named_targets_share_without_catalog() {
        let hooks = parse_json(r#"[{"target":"on_hit","owner":"a"},{"target":"on_hit","owner":"b"},{"target":"on_hit","owner":"a"}]"#).unwrap();
        let mut r = Report::new("hooks-audit");
        audit(&Inputs { hooks: &hooks, catalog: None, parity: None }, &mut r);
        assert_eq!(r.findings.len(), 1);
        assert_eq!(r.findings[0]["kind"], "shared-point");
    }

    #[test]
    fn same_owner_twice_is_not_shared() {
        let hooks = parse_text("00200010 0 luau a entry\n00200010 1 native a direct\n");
        let c = cat();
        let mut r = Report::new("hooks-audit");
        audit(&Inputs { hooks: &hooks, catalog: Some(&c), parity: None }, &mut r);
        assert!(r.findings.is_empty());
    }
}
