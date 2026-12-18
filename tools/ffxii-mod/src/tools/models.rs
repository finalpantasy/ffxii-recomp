//! Model swap tool: list character and monster models (`*.dae.phyre`), and make a mod that
//! serves model B's files at model A's archive paths, with a compatibility check (skeleton
//! joint and bone-remap counts, node count, texture imports, animation files) that warns on
//! every difference. The phyre cluster header is read as in `tools/phyre-model`
//! (`analysis/formats/phyre-model.md`); nothing is rewritten inside the files.
use super::textures::{arg_s, arg_u, name_match, schema, snapshot};
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn u32a(d: &[u8], o: usize) -> usize {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).unwrap_or(0)
}

/// Per-class instance counts of a PhyreEngine D3D11 cluster, plus its asset import names.
pub fn classes(d: &[u8]) -> Result<(BTreeMap<String, usize>, Vec<String>), String> {
    if d.len() < 0x78 || &d[0..4] != b"RYHP" || &d[12..16] != b"11XD" {
        return Err("not a PhyreEngine D3D11 cluster".into());
    }
    let ns = u32a(d, 8);
    let nlists = u32a(d, 0x10);
    let (nt, nc, nm) = (u32a(d, 0x5c), u32a(d, 0x60), u32a(d, 0x64));
    if nlists > 10_000 || nc > 10_000 || nt > 100_000 || nm > 100_000 {
        return Err("implausible cluster header".into());
    }
    let cbase = 0x74 + 4 * nt;
    let sbase = cbase + 36 * nc + 24 * nm;
    let sname = |o: usize| -> String {
        let s = sbase + o;
        let Some(r) = d.get(s..) else { return String::new() };
        let e = r.iter().position(|&b| b == 0).unwrap_or(0);
        String::from_utf8_lossy(&r[..e]).into_owned()
    };
    let names: Vec<String> = (0..nc).map(|i| sname(u32a(d, cbase + 36 * i + 8))).collect();
    let hbase = 0x54 + ns;
    let mut m = BTreeMap::new();
    for i in 0..nlists {
        let h = hbase + 36 * i;
        if h + 8 > d.len() {
            return Err("list headers run past the file".into());
        }
        let cid = u32a(d, h);
        let count = u32a(d, h + 4);
        if let Some(n) = names.get(cid.wrapping_sub(1)) {
            *m.entry(n.clone()).or_insert(0) += count;
        }
    }
    let mut imports: Vec<String> = Vec::new();
    for run in d.split(|&b| b == 0) {
        if run.len() >= 5 && run.iter().all(|&b| (0x20..0x7f).contains(&b)) {
            let s = String::from_utf8_lossy(run).into_owned();
            if (s.starts_with("tex_") || s.ends_with(".dds") || s.contains(".fx#")) && !imports.contains(&s) {
                imports.push(s);
            }
        }
    }
    Ok((m, imports))
}

/// Model root folder: the path up to the folder named like the file stem (cNNNN), else the file's folder.
pub fn model_root(path: &str) -> String {
    let stem = path.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("");
    let parts: Vec<&str> = path.split('/').collect();
    if let Some(i) = parts[..parts.len() - 1].iter().rposition(|p| *p == stem) {
        return parts[..=i].join("/");
    }
    parts[..parts.len() - 1].join("/")
}

fn is_model(n: &str) -> bool {
    n.ends_with(".dae.phyre") && (n.starts_with("chr/") || n.contains("/chr/") || n.contains("monster") || n.contains("/mon"))
}

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("models_list", "List character and monster models (*.dae.phyre) with their root folder and file count.", schema(json!({"find": {"type": "string"}, "limit": {"type": "integer"}, "offset": {"type": "integer"}}), &[])),
        ("model_check", "Compare two models (root folder or .dae.phyre path): joints, bone remaps, nodes, texture/shader imports, animation and other files.", schema(json!({"target": {"type": "string"}, "source": {"type": "string"}}), &["target", "source"])),
        ("model_swap", "Write a mod that serves the source model's files at the target model's archive paths (files with a counterpart only), with the compatibility check and warnings.", schema(json!({"mod": {"type": "string"}, "target": {"type": "string"}, "source": {"type": "string"}}), &["mod", "target", "source"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "models_list" => models_list(ctx, a),
        "model_check" => model_check(ctx, a).map(|r| r.0),
        "model_swap" => model_swap(ctx, a),
        _ => return None,
    })
}

fn models_list(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let find = arg_s(a, "find");
    let names = ctx.game()?.vbf.names();
    let mut roots: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for n in names.iter().filter(|n| is_model(n)) {
        if find.as_ref().map_or(true, |f| name_match(f, n)) {
            roots.entry(model_root(n)).or_default().push(n.clone());
        }
    }
    let (off, lim) = (arg_u(a, "offset", 0), arg_u(a, "limit", 100));
    let rows: Vec<Value> = roots
        .iter()
        .skip(off)
        .take(lim)
        .map(|(r, ms)| {
            let pre = format!("{r}/");
            let files = names.iter().filter(|n| n.starts_with(&pre)).count();
            json!({"root": r, "models": ms, "files": files})
        })
        .collect();
    Ok(json!({"total": roots.len(), "models": rows}))
}

fn root_of(ctx: &mut Ctx, s: &str) -> Result<(String, Vec<String>), String> {
    let s = s.trim_end_matches('/').to_lowercase();
    let root = if s.ends_with(".dae.phyre") { model_root(&s) } else { s };
    let pre = format!("{root}/");
    let files: Vec<String> = ctx.game()?.vbf.names().into_iter().filter(|n| n.starts_with(&pre)).collect();
    if !files.iter().any(|n| n.ends_with(".dae.phyre")) {
        return Err(format!("{root} holds no .dae.phyre model"));
    }
    Ok((root, files))
}

fn stem(root: &str) -> &str {
    root.rsplit('/').next().unwrap_or(root)
}

/// Relative path with the model's own id replaced by `{id}`, so c1004/mws/c1004.dae.phyre matches c2001/mws/c2001.dae.phyre.
fn rel_key(root: &str, path: &str) -> String {
    path[root.len() + 1..].replace(stem(root), "{id}")
}

type Plan = Vec<(String, String)>;

fn model_check(ctx: &mut Ctx, a: &Value) -> Result<(Value, Plan, Vec<String>), String> {
    let (troot, tfiles) = root_of(ctx, &arg_s(a, "target").ok_or("target is required")?)?;
    let (sroot, sfiles) = root_of(ctx, &arg_s(a, "source").ok_or("source is required")?)?;
    let tk: BTreeMap<String, String> = tfiles.iter().map(|f| (rel_key(&troot, f), f.clone())).collect();
    let sk: BTreeMap<String, String> = sfiles.iter().map(|f| (rel_key(&sroot, f), f.clone())).collect();
    let mut plan = Plan::new();
    let mut warnings = Vec::new();
    let mut per_model = Vec::new();
    for (k, t) in &tk {
        let Some(s) = sk.get(k) else { continue };
        plan.push((t.clone(), s.clone()));
        if t.ends_with(".dae.phyre") {
            let g = ctx.game()?;
            let (tc, ti) = classes(&g.read(t)?)?;
            let (sc, si) = classes(&g.read(s)?)?;
            for c in ["PSkeletonJointBounds", "PSkinBoneRemap", "PNode", "PMeshSegment"] {
                let (x, y) = (tc.get(c).copied().unwrap_or(0), sc.get(c).copied().unwrap_or(0));
                if x != y {
                    warnings.push(format!("{k}: {c} count differs (target {x}, source {y})"));
                }
            }
            let strip = |v: &[String]| -> BTreeSet<String> { v.iter().filter(|s| s.starts_with("tex_") || s.ends_with(".dds")).cloned().collect() };
            let (ts, ss) = (strip(&ti), strip(&si));
            if ts.len() != ss.len() {
                warnings.push(format!("{k}: texture import count differs (target {}, source {})", ts.len(), ss.len()));
            }
            per_model.push(json!({"file": k, "target": {"classes": tc, "imports": ti}, "source": {"classes": sc, "imports": si}}));
        }
    }
    let only_t: Vec<&String> = tk.keys().filter(|k| !sk.contains_key(*k)).collect();
    let only_s: Vec<&String> = sk.keys().filter(|k| !tk.contains_key(*k)).collect();
    let anim = |v: &[&String]| v.iter().filter(|k| k.ends_with(".mot") || k.contains("/mot") || k.contains("anim")).count();
    if !only_t.is_empty() {
        warnings.push(format!("{} target files have no source counterpart and stay original ({} animation-like)", only_t.len(), anim(&only_t)));
    }
    if !only_s.is_empty() {
        warnings.push(format!("{} source files have no target counterpart and are not served ({} animation-like)", only_s.len(), anim(&only_s)));
    }
    if plan.is_empty() {
        return Err("no file of the source matches a target file path".into());
    }
    let v = json!({"target": troot, "source": sroot, "matched": plan.len(), "target_only": only_t, "source_only": only_s, "models": per_model, "warnings": warnings, "compatible": warnings.is_empty()});
    Ok((v, plan, warnings))
}

fn model_swap(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let id = arg_s(a, "mod").ok_or("mod is required")?;
    let (mut report, plan, _w) = model_check(ctx, a)?;
    let mods = ctx.mods()?;
    mods.ensure(&id, None, Some("cosmetic"), None)?;
    let snap = snapshot(ctx, &id)?;
    let mut written = Vec::new();
    for (t, s) in &plan {
        let bytes = ctx.game()?.read(s)?;
        let p = mods.write_game_file(&id, t, &bytes)?;
        if std::fs::read(&p).map_err(|e| e.to_string())? != bytes {
            return Err(format!("{} did not read back", p.display()));
        }
        written.push(json!({"path": t, "from": s, "bytes": bytes.len()}));
    }
    report["mod"] = json!(id);
    report["written"] = json!(written);
    report["snapshot"] = snap;
    report["in_game"] = json!("not verified by this op; load the target in game to check");
    Ok(report)
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::tools::textures::t::ctx_with_mods;

    #[test]
    fn root_and_key() {
        assert_eq!(model_root("chr/chara/c10/c1004/mws/c1004.dae.phyre"), "chr/chara/c10/c1004");
        assert_eq!(rel_key("chr/chara/c10/c1004", "chr/chara/c10/c1004/mws/c1004.dae.phyre"), "mws/{id}.dae.phyre");
    }

    #[test]
    fn op_models_list() {
        let Some((mut ctx, dir)) = ctx_with_mods("mdl") else { return };
        let v = models_list(&mut ctx, &json!({"find": "chr/chara/", "limit": 3})).unwrap();
        assert!(v["total"].as_u64().unwrap() > 10, "{v}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn op_model_check_and_swap() {
        let Some((mut ctx, dir)) = ctx_with_mods("mdsw") else { return };
        let v = models_list(&mut ctx, &json!({"find": "chr/chara/c10/", "limit": 2})).unwrap();
        let r: Vec<String> = v["models"].as_array().unwrap().iter().map(|m| m["root"].as_str().unwrap().to_string()).collect();
        assert_eq!(r.len(), 2, "{v}");
        let (same, _, w) = model_check(&mut ctx, &json!({"target": r[0], "source": r[0]})).unwrap();
        assert!(w.is_empty() && same["compatible"] == true, "{same}");
        let sw = model_swap(&mut ctx, &json!({"mod": "mswap", "target": r[0], "source": r[1]})).unwrap();
        eprintln!("SWAP {} <- {} warnings {}", r[0], r[1], sw["warnings"]);
        let first = &sw["written"][0];
        let p = ctx.mods().unwrap().dir("mswap").unwrap().join("files").join(first["path"].as_str().unwrap());
        assert_eq!(std::fs::read(p).unwrap(), ctx.game().unwrap().read(first["from"].as_str().unwrap()).unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }
}
