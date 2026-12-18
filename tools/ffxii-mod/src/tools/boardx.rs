// License-board editor extras: fill, mirror, shift, validate, and a text-grid export/import. Each edit reads the
// board from the mod (if it already holds one) or from the archive, and writes the whole board file to both
// language folders of the mod, as board_edit does.
use crate::board::{self, Board, EMPTY, H, JOBS, W};
use crate::ops::Ctx;
use serde_json::{json, Value};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let t = |d: &str| json!({"type": "string", "description": d});
    let board = json!({"description": "board number 1-12 or job name (e.g. Knight)"});
    vec![
        ("board_fill", "Fill a rectangle or a path of board cells with one license (empty cells only unless overwrite)", s(json!({"mod": t("mod id"), "board": board, "license": json!({"description": "license id, or name (needs the archive); null clears the cells"}), "rect": json!({"type":"object","description":"{x,y,w,h}"}), "path": json!({"type":"array","description":"[[x,y],...] cells"}), "overwrite": json!({"type":"boolean"})}), &["mod", "board", "license"])),
        ("board_mirror", "Flip a license board left-right (axis h) or top-bottom (axis v)", s(json!({"mod": t("mod id"), "board": board, "axis": t("h (left-right) or v (top-bottom)")}), &["mod", "board", "axis"])),
        ("board_shift", "Move every board cell by dx, dy (errors when a cell would leave the 24x24 grid unless wrap)", s(json!({"mod": t("mod id"), "board": board, "dx": json!({"type":"integer"}), "dy": json!({"type":"integer"}), "wrap": json!({"type":"boolean"})}), &["mod", "board"])),
        ("board_validate", "Check a board: one connected group, known licenses, no repeats, unique Quickening/Esper licenses across boards", s(json!({"mod": t("mod id (optional; else the archive boards)"), "board": json!({"description": "board number, job name, or \"all\""}), "unique": json!({"type":"array","description":"license ids or names that may sit on one board only (default: names containing Quickening or Esper)"})}), &["board"])),
        ("board_export", "Write a board as a 24-line text grid (license ids, '.' for empty)", s(json!({"mod": t("mod id (optional)"), "board": board, "out": t("file to write (optional)")}), &["board"])),
        ("board_import", "Set a board from a text grid (as board_export writes it)", s(json!({"mod": t("mod id"), "board": board, "grid": t("the grid text"), "file": t("or a file holding it")}), &["mod", "board"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "board_fill" => fill_op(ctx, a),
        "board_mirror" => mirror_op(ctx, a),
        "board_shift" => shift_op(ctx, a),
        "board_validate" => validate_op(ctx, a),
        "board_export" => export_op(ctx, a),
        "board_import" => import_op(ctx, a),
        _ => return None,
    })
}

// --- pure board functions ---------------------------------------------------------------------------------------

pub fn fill(b: &mut Board, cells: &[(usize, usize)], lic: u16, overwrite: bool) -> Result<usize, String> {
    let mut n = 0;
    for &(x, y) in cells {
        if x >= W || y >= H {
            return Err(format!("cell ({x},{y}) is outside the {W}x{H} board"));
        }
        if overwrite || b.get(x, y) == EMPTY || lic == EMPTY {
            if b.get(x, y) != lic {
                b.set(x, y, lic);
                n += 1;
            }
        }
    }
    Ok(n)
}

pub fn mirror(b: &Board, horizontal: bool) -> Board {
    let mut o = b.clone();
    for y in 0..H {
        for x in 0..W {
            let (sx, sy) = if horizontal { (W - 1 - x, y) } else { (x, H - 1 - y) };
            o.set(x, y, b.get(sx, sy));
        }
    }
    o
}

pub fn shift(b: &Board, dx: i64, dy: i64, wrap: bool) -> Result<Board, String> {
    let mut o = Board { cells: vec![EMPTY; W * H] };
    for y in 0..H {
        for x in 0..W {
            let v = b.get(x, y);
            if v == EMPTY {
                continue;
            }
            let (mut nx, mut ny) = (x as i64 + dx, y as i64 + dy);
            if wrap {
                nx = nx.rem_euclid(W as i64);
                ny = ny.rem_euclid(H as i64);
            } else if nx < 0 || ny < 0 || nx >= W as i64 || ny >= H as i64 {
                return Err(format!("cell ({x},{y}) would move to ({nx},{ny}), outside the board; shift less or pass wrap"));
            }
            o.set(nx as usize, ny as usize, v);
        }
    }
    Ok(o)
}

pub fn to_grid(b: &Board) -> String {
    let mut s = String::new();
    for y in 0..H {
        let row: Vec<String> = (0..W).map(|x| match b.get(x, y) { EMPTY => format!("{:>4}", "."), v => format!("{v:>4}") }).collect();
        s += row.join(" ").trim_end();
        s.push('\n');
    }
    s
}

pub fn from_grid(text: &str) -> Result<Board, String> {
    let rows: Vec<&str> = text.lines().map(|l| l.split('#').next().unwrap().trim()).filter(|l| !l.is_empty()).collect();
    if rows.len() != H {
        return Err(format!("grid has {} rows; need {H}", rows.len()));
    }
    let mut b = Board { cells: vec![EMPTY; W * H] };
    for (y, r) in rows.iter().enumerate() {
        let toks: Vec<&str> = r.split_whitespace().collect();
        if toks.len() != W {
            return Err(format!("row {} has {} cells; need {W}", y + 1, toks.len()));
        }
        for (x, t) in toks.iter().enumerate() {
            let v = if *t == "." { EMPTY } else {
                let n = match t.strip_prefix("0x") { Some(h) => u32::from_str_radix(h, 16), None => t.parse::<u32>() }.map_err(|_| format!("row {} column {}: '{t}' is not a license id or '.'", y + 1, x + 1))?;
                if n >= EMPTY as u32 { return Err(format!("row {} column {}: id {n} is too large", y + 1, x + 1)); }
                n as u16
            };
            b.set(x, y, v);
        }
    }
    Ok(b)
}

/// Problems with one board. `is_unique` marks licenses that may exist on one board only; `seen` carries them across boards.
pub fn validate(b: &Board, n: usize, known: Option<usize>, is_unique: &dyn Fn(u16) -> bool, seen: &mut std::collections::HashMap<u16, usize>) -> Vec<String> {
    let mut p = vec![];
    let filled = b.cells.iter().filter(|&&c| c != EMPTY).count();
    if filled == 0 {
        p.push(format!("board {n}: empty"));
        return p;
    }
    let isl = b.islands();
    if !isl.is_empty() {
        let l: Vec<String> = isl.iter().map(|(x, y)| format!("({x},{y})")).collect();
        p.push(format!("board {n}: {} cell(s) not connected to the start group: {}", isl.len(), l.join(" ")));
    }
    let mut count: std::collections::HashMap<u16, usize> = Default::default();
    for (i, &c) in b.cells.iter().enumerate() {
        if c == EMPTY { continue; }
        *count.entry(c).or_default() += 1;
        if let Some(k) = known { if c as usize >= k { p.push(format!("board {n}: cell ({},{}) holds unknown license {c}", i % W, i / W)); } }
    }
    let mut dup: Vec<_> = count.iter().filter(|(_, &v)| v > 1).map(|(&k, _)| k).collect();
    dup.sort();
    for d in dup { p.push(format!("board {n}: license {d} appears {} times", count[&d])); }
    let mut ids: Vec<u16> = count.keys().copied().collect();
    ids.sort();
    for id in ids {
        if is_unique(id) {
            if let Some(&other) = seen.get(&id) {
                if other != n { p.push(format!("board {n}: unique license {id} is also on board {other} (one holder only)")); }
            } else { seen.insert(id, n); }
        }
    }
    p
}

// --- ops --------------------------------------------------------------------------------------------------------

pub fn board_number(v: &Value) -> Result<usize, String> {
    if let Some(n) = v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) {
        return if (1..=12).contains(&n) { Ok(n as usize) } else { Err(format!("board {n}: use 1-12")) };
    }
    let s = v.as_str().ok_or("board: give a number 1-12 or a job name")?;
    JOBS.iter().position(|j| j.eq_ignore_ascii_case(s)).map(|i| i + 1).ok_or_else(|| format!("unknown board '{s}'"))
}

/// The board as the mod has it, else from the archive. Returns the bytes too (they carry trailing data).
fn load(ctx: &mut Ctx, m: Option<&str>, n: usize) -> Result<(Board, Vec<u8>), String> {
    if let Some(m) = m {
        let d = ctx.mods()?.dir(m)?;
        for lang in board::LANGS {
            if let Ok(b) = std::fs::read(d.join("files").join(board::path(lang, n))) {
                return Ok((Board::parse(&b)?, b));
            }
        }
    }
    let b = ctx.game()?.read(&board::path("in", n))?;
    Ok((Board::parse(&b)?, b))
}

fn store(ctx: &mut Ctx, m: &str, n: usize, b: &Board, orig: &[u8]) -> Result<Value, String> {
    let mods = ctx.mods()?;
    mods.ensure(m, None, Some("gameplay"), None)?;
    let bytes = b.bytes(orig);
    for lang in board::LANGS {
        mods.write_game_file(m, &board::path(lang, n), &bytes)?;
    }
    // verify what was written
    for lang in board::LANGS {
        let back = std::fs::read(mods.dir(m)?.join("files").join(board::path(lang, n))).map_err(|e| e.to_string())?;
        if Board::parse(&back)? != *b { return Err("board file did not read back as written".into()); }
    }
    Ok(json!({"mod": m, "board": n, "job": JOBS[n - 1], "cells": b.cells.iter().filter(|&&c| c != EMPTY).count(), "islands": b.islands().len()}))
}

fn pos(v: &Value) -> Result<(usize, usize), String> {
    let g = |k: &str, i: usize| v.get(k).or_else(|| v.get(i)).and_then(Value::as_u64).map(|x| x as usize);
    match (g("x", 0), g("y", 1)) { (Some(x), Some(y)) => Ok((x, y)), _ => Err("a cell is [x,y] or {x,y}".into()) }
}

fn modarg(a: &Value) -> Result<&str, String> { a["mod"].as_str().ok_or_else(|| "mod: a mod id is required".to_string()) }

fn license_arg(ctx: &mut Ctx, v: &Value) -> Result<u16, String> {
    if let Some(n) = v.as_u64() { return u16::try_from(n).map_err(|_| "license id too large".to_string()); }
    if v.is_null() { return Ok(EMPTY); }
    if let Some(s) = v.as_str() {
        if let Some(n) = s.strip_prefix("0x").and_then(|h| u16::from_str_radix(h, 16).ok()).or_else(|| s.parse().ok()) { return Ok(n); }
    }
    let d = ctx.data()?;
    board::resolve(&d.licenses, v)
}

fn fill_op(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (m, n) = (modarg(a)?, board_number(&a["board"])?);
    let lic = license_arg(ctx, &a["license"])?;
    let mut cells = vec![];
    if let Some(r) = a.get("rect").filter(|r| r.is_object()) {
        let g = |k: &str| r[k].as_u64().ok_or(format!("rect.{k} is required")).map(|v| v as usize);
        let (x, y, w, h) = (g("x")?, g("y")?, g("w")?, g("h")?);
        if x + w > W || y + h > H { return Err(format!("rect goes outside the {W}x{H} board")); }
        for yy in y..y + h { for xx in x..x + w { cells.push((xx, yy)); } }
    }
    if let Some(p) = a["path"].as_array() { for c in p { cells.push(pos(c)?); } }
    if cells.is_empty() { return Err("give a rect {x,y,w,h} or a path [[x,y],...]".into()); }
    let (mut b, orig) = load(ctx, Some(m), n)?;
    let changed = fill(&mut b, &cells, lic, a["overwrite"].as_bool().unwrap_or(false))?;
    let mut r = store(ctx, m, n, &b, &orig)?;
    r["changed"] = json!(changed);
    r["license"] = json!(lic);
    Ok(r)
}

fn mirror_op(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (m, n) = (modarg(a)?, board_number(&a["board"])?);
    let h = match a["axis"].as_str().map(str::to_ascii_lowercase).as_deref() { Some("h") | Some("horizontal") => true, Some("v") | Some("vertical") => false, _ => return Err("axis: h (left-right) or v (top-bottom)".into()) };
    let (b, orig) = load(ctx, Some(m), n)?;
    store(ctx, m, n, &mirror(&b, h), &orig)
}

fn shift_op(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (m, n) = (modarg(a)?, board_number(&a["board"])?);
    let (b, orig) = load(ctx, Some(m), n)?;
    let nb = shift(&b, a["dx"].as_i64().unwrap_or(0), a["dy"].as_i64().unwrap_or(0), a["wrap"].as_bool().unwrap_or(false))?;
    store(ctx, m, n, &nb, &orig)
}

fn validate_op(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let m = a["mod"].as_str();
    let nums: Vec<usize> = if a["board"].as_str() == Some("all") { (1..=12).collect() } else { vec![board_number(&a["board"])?] };
    // names, when the archive is there (the check still runs without them)
    let names: Option<Vec<String>> = ctx.data().ok().map(|d| d.licenses.iter().map(|l| l.name.to_lowercase()).collect());
    let explicit: Vec<Value> = a["unique"].as_array().cloned().unwrap_or_default();
    let mut uniq_ids: Vec<u16> = vec![];
    for u in &explicit { uniq_ids.push(license_arg(ctx, u)?); }
    let is_unique = |id: u16| -> bool {
        if !explicit.is_empty() { return uniq_ids.contains(&id); }
        names.as_ref().and_then(|n| n.get(id as usize)).map_or(false, |n| n.contains("quickening") || n.contains("esper"))
    };
    let known = names.as_ref().map(|n| n.len());
    let mut seen = Default::default();
    let mut problems = vec![];
    for n in &nums {
        let (b, _) = load(ctx, m, *n)?;
        problems.extend(validate(&b, *n, known, &is_unique, &mut seen));
    }
    Ok(json!({"ok": problems.is_empty(), "boards": nums, "problems": problems,
        "note": if names.is_some() || !explicit.is_empty() { "unique licenses: by explicit list, or by name (Quickening/Esper) - the game's own kind byte is not confirmed" } else { "archive not available: license names and the Quickening/Esper rule were not checked" }}))
}

fn export_op(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let n = board_number(&a["board"])?;
    let (b, _) = load(ctx, a["mod"].as_str(), n)?;
    let g = to_grid(&b);
    if let Some(o) = a["out"].as_str() { std::fs::write(o, &g).map_err(|e| format!("{o}: {e}"))?; }
    Ok(json!({"board": n, "job": JOBS[n - 1], "grid": g}))
}

fn import_op(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (m, n) = (modarg(a)?, board_number(&a["board"])?);
    let text = match (a["grid"].as_str(), a["file"].as_str()) {
        (Some(g), _) => g.to_string(),
        (None, Some(f)) => std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?,
        _ => return Err("give grid text or a file".into()),
    };
    let nb = from_grid(&text)?;
    let (_, orig) = load(ctx, Some(m), n)?;
    store(ctx, m, n, &nb, &orig)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ffxii-mod-bx-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// A fixture board: a row of 5 licenses at y=0 plus a lone cell at (10,10).
    fn fixture(root: &std::path::Path, m: &str, n: usize, lone: bool) {
        let mut b = Board { cells: vec![EMPTY; W * H] };
        for x in 0..5 { b.set(x, 0, 100 + x as u16); }
        if lone { b.set(10, 10, 200); }
        let mut orig = b"licd".to_vec();
        orig.extend_from_slice(&[24, 0, 24, 0]);
        orig.extend(std::iter::repeat(0xFF).take(2 * W * H));
        let bytes = b.bytes(&orig);
        for l in board::LANGS {
            let p = root.join(m).join("files").join(board::path(l, n));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, &bytes).unwrap();
        }
        std::fs::write(root.join(m).join("mod.ini"), format!("id = {m}\nname = {m}\nversion = 1.0\n")).unwrap();
    }
    fn ctx(root: &std::path::Path) -> Ctx { Ctx::new(Some("Z:/none/none.vbf"), Some(root.to_str().unwrap())) }
    fn run(c: &mut Ctx, op: &str, a: Value) -> Result<Value, String> { call(c, op, &a).unwrap() }
    fn read(root: &std::path::Path, m: &str, n: usize) -> Board {
        Board::parse(&std::fs::read(root.join(m).join("files").join(board::path("in", n))).unwrap()).unwrap()
    }

    #[test]
    fn board_fill_rect_and_path() {
        let r = tmp("fill");
        fixture(&r, "m", 5, false);
        let mut c = ctx(&r);
        let o = run(&mut c, "board_fill", json!({"mod":"m","board":5,"license":300,"rect":{"x":0,"y":1,"w":3,"h":1}})).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(o["changed"], 3);
        run(&mut c, "board_fill", json!({"mod":"m","board":"Knight","license":301,"path":[[0,0],[3,1]]})).unwrap();
        let b = read(&r, "m", 5);
        assert_eq!((b.get(0, 1), b.get(2, 1), b.get(3, 1), b.get(0, 0)), (300, 300, 301, 100), "overwrite is off by default");
        run(&mut c, "board_fill", json!({"mod":"m","board":5,"license":301,"path":[[0,0]],"overwrite":true})).unwrap();
        assert_eq!(read(&r, "m", 5).get(0, 0), 301);
        assert!(run(&mut c, "board_fill", json!({"mod":"m","board":5,"license":1,"rect":{"x":23,"y":0,"w":2,"h":1}})).is_err());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn board_mirror_flips_and_twice_restores() {
        let r = tmp("mirror");
        fixture(&r, "m", 1, false);
        let mut c = ctx(&r);
        run(&mut c, "board_mirror", json!({"mod":"m","board":1,"axis":"h"})).unwrap();
        let b = read(&r, "m", 1);
        assert_eq!((b.get(23, 0), b.get(19, 0), b.get(0, 0)), (100, 104, EMPTY));
        run(&mut c, "board_mirror", json!({"mod":"m","board":1,"axis":"h"})).unwrap();
        assert_eq!(read(&r, "m", 1).get(0, 0), 100);
        run(&mut c, "board_mirror", json!({"mod":"m","board":1,"axis":"v"})).unwrap();
        assert_eq!(read(&r, "m", 1).get(0, 23), 100);
        assert!(run(&mut c, "board_mirror", json!({"mod":"m","board":1,"axis":"x"})).is_err());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn board_shift_moves_and_refuses_edges() {
        let r = tmp("shift");
        fixture(&r, "m", 2, false);
        let mut c = ctx(&r);
        run(&mut c, "board_shift", json!({"mod":"m","board":2,"dx":3,"dy":2})).unwrap();
        let b = read(&r, "m", 2);
        assert_eq!((b.get(3, 2), b.get(7, 2), b.get(0, 0)), (100, 104, EMPTY));
        assert!(run(&mut c, "board_shift", json!({"mod":"m","board":2,"dx":-4})).is_err());
        run(&mut c, "board_shift", json!({"mod":"m","board":2,"dx":-4,"wrap":true})).unwrap();
        assert_eq!(read(&r, "m", 2).get(23, 2), 100);
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn board_validate_finds_island_and_unique_clash() {
        let r = tmp("validate");
        fixture(&r, "m", 1, true);
        fixture(&r, "m", 2, false);
        let mut c = ctx(&r);
        let o = run(&mut c, "board_validate", json!({"mod":"m","board":1})).unwrap();
        assert_eq!(o["ok"], false);
        assert!(o["problems"][0].as_str().unwrap().contains("(10,10)"), "{o}");
        let o = run(&mut c, "board_validate", json!({"mod":"m","board":2})).unwrap();
        assert_eq!(o["ok"], true, "{o}");
        // 100 sits on boards 1 and 2: unique clash when listed
        let o = run(&mut c, "board_validate", json!({"mod":"m","board":"all","unique":[100]}));
        // boards 3-12 are missing from the fixture mod and the archive is absent
        assert!(o.is_err());
        let (b1, _) = load(&mut c, Some("m"), 1).unwrap();
        let (b2, _) = load(&mut c, Some("m"), 2).unwrap();
        let mut seen = Default::default();
        let uniq = |id: u16| id == 100;
        assert!(validate(&b1, 1, None, &uniq, &mut seen).iter().all(|p| !p.contains("unique")));
        assert!(validate(&b2, 2, None, &uniq, &mut seen).iter().any(|p| p.contains("also on board 1")));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn board_export_import_round_trips() {
        let r = tmp("grid");
        fixture(&r, "m", 3, true);
        fixture(&r, "n", 3, false);
        let mut c = ctx(&r);
        let g = run(&mut c, "board_export", json!({"mod":"m","board":3})).unwrap()["grid"].as_str().unwrap().to_string();
        assert_eq!(g.lines().count(), 24);
        run(&mut c, "board_import", json!({"mod":"n","board":3,"grid":g})).unwrap();
        assert!(read(&r, "n", 3) == read(&r, "m", 3));
        assert!(run(&mut c, "board_import", json!({"mod":"n","board":3,"grid":"1 2 3"})).is_err());
        let _ = std::fs::remove_dir_all(r);
    }
}
