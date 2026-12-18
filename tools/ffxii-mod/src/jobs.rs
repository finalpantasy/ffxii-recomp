// Custom jobs: a license board plus a name, kept in the mod as `jobs/<id>.json`. A job reaches the game in one of two
// ways. It can take one of the game's 12 job slots (`replaces`): its board goes to files/.../board_N.bin and its
// name to the menu text patch. Or it is added as an extra job: it gets a game job id from 12 up (`game_id`, kept for
// good so saves stay valid) and the recomp reads `jobs/extra/<game_id>.txt` (name, then up to two description
// lines) and `jobs/extra/<game_id>.bin` (its board); the job wheel shows extra jobs on further pages
// (src/extra_jobs.cpp).
use crate::board::{self, Board, EMPTY, H, JOBS, LANGS, W};
use crate::game::Game;
use crate::modfs::Mods;
use serde_json::{json, Value};

/// Languages whose menu text uses the Latin letters a typed name has.
const NAME_LANGS: [&str; 5] = ["us", "fr", "de", "it", "es"];
/// `menu_command.bin` strings 5-16 are the job names, in board order.
pub const NAME_STRING: usize = 4;
pub const NAME_MAX: usize = 20;
/// `menu_message.bin` strings 104-115 are the job wheel's descriptions: two lines, then the "Preview License Board" line.
const ABOUT_STRING: usize = 103;
pub const ABOUT_LINE: usize = 80;

#[derive(Clone)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub from: String,
    /// Up to two lines for the job wheel; empty uses the description of the job it started from.
    pub about: String,
    pub slot: Option<usize>,
    /// Game job id (12-119) while added as an extra job; kept when the job takes a slot, so it comes back the same.
    pub extra: Option<u8>,
    pub board: Board,
}

pub const EXTRA_FIRST: u8 = 12;
pub const EXTRA_LAST: u8 = 119;

fn extra_dir(mods: &Mods, m: &str) -> Result<std::path::PathBuf, String> {
    Ok(mods.dir(m)?.join("jobs").join("extra"))
}

/// Game job ids that other mods' extra jobs use: two mods must not share one.
fn ids_elsewhere(mods: &Mods, m: &str) -> std::collections::HashSet<u8> {
    let mine = mods.dir(m).ok();
    let mut out = std::collections::HashSet::new();
    for v in mods.list() {
        let d = std::path::PathBuf::from(v["dir"].as_str().unwrap_or(""));
        if Some(&d) == mine.as_ref() {
            continue;
        }
        for e in std::fs::read_dir(d.join("jobs").join("extra")).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "txt") {
                if let Some(n) = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u8>().ok()) {
                    out.insert(n);
                }
            }
        }
    }
    out
}

/// Every added job in the mods folder, for the job wheel picture: game id, name and mod.
fn wheel_all(mods: &Mods) -> Vec<Value> {
    let mut out = vec![];
    for v in mods.list() {
        let d = std::path::PathBuf::from(v["dir"].as_str().unwrap_or(""));
        for e in std::fs::read_dir(d.join("jobs").join("extra")).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "txt") {
                continue;
            }
            let Some(n) = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u8>().ok()).filter(|n| (EXTRA_FIRST..=EXTRA_LAST).contains(n)) else { continue };
            let name = std::fs::read_to_string(&p).unwrap_or_default().lines().next().unwrap_or("").trim().to_string();
            out.push(json!({"game_id": n, "name": name, "mod": v["id"], "page": n / 12 + 1, "sign": n % 12}));
        }
    }
    out.sort_by_key(|v| v["game_id"].as_u64());
    out
}

/// The lowest game job id no extra job uses yet.
fn free_extra(mods: &Mods, m: &str) -> Result<u8, String> {
    let mut used = ids_elsewhere(mods, m);
    used.extend(list(mods, m).iter().filter_map(|j| j.extra));
    (EXTRA_FIRST..=EXTRA_LAST).find(|n| !used.contains(n)).ok_or(format!("all {} extra job ids are in use", EXTRA_LAST - EXTRA_FIRST + 1))
}

fn drop_extra(mods: &Mods, m: &str, n: u8) -> Result<(), String> {
    let d = extra_dir(mods, m)?;
    for ext in ["txt", "bin"] {
        let p = d.join(format!("{n}.{ext}"));
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    Ok(())
}

fn menu_path(lang: &str) -> String {
    format!("ps2data/image/ff12/test_battle/{lang}/binaryfile/menu_command.bin")
}

fn about_path(lang: &str) -> String {
    format!("ps2data/image/ff12/test_battle/{lang}/binaryfile/menu_message.bin")
}

pub fn check_about(text: &str) -> Result<String, String> {
    let lines: Vec<&str> = text.trim().lines().map(str::trim).collect();
    if lines.len() > 2 || lines.iter().any(|l| l.chars().count() > ABOUT_LINE) {
        return Err(format!("job description: up to two lines of {ABOUT_LINE} characters"));
    }
    if text.contains(['{', '}', '\\']) {
        return Err("job description: letters, digits, spaces and plain punctuation".into());
    }
    let t = lines.join("\n");
    crate::textfmt::encode(&t, false).map_err(|e| format!("job description: the game's font cannot show it ({e})"))?;
    Ok(t)
}

/// The original description of slot `n`, as patch text.
fn original_about(g: &mut Game, lang: &str, n: usize) -> Option<String> {
    let u = crate::textfmt::units(&g.read(&about_path(lang)).ok()?).ok()?;
    // The preview button is a control code whose two argument bytes also have glyphs.
    Some(crate::textfmt::decode_text(u.get(&format!("s {}", ABOUT_STRING + n))?.strip_suffix(&[0])?).replace("{0F}où", "{0F 48 80}"))
}

/// The patch text for a job in slot `n`: its own lines, or those of the job it started from.
fn about_text(g: &mut Game, lang: &str, n: usize, j: &Job) -> Option<String> {
    if j.about.is_empty() {
        if let Some(o) = JOBS.iter().position(|x| *x == j.from) {
            return original_about(g, lang, o + 1);
        }
    }
    let old = original_about(g, lang, n)?;
    let hint = old.rsplit("\\n").next()?;
    let about = if j.about.is_empty() { "A custom job." } else { &j.about };
    Some(format!("{}\\n{hint}", about.replace('\n', "\\n")))
}

pub fn slot(v: &Value) -> Result<Option<usize>, String> {
    if v.is_null() {
        return Ok(None);
    }
    let s = v.as_str().unwrap_or("").trim().to_lowercase();
    if s == "none" || s == "later" {
        return Ok(None);
    }
    if let Some(n) = v.as_u64().or_else(|| s.parse().ok()) {
        return if (1..=12).contains(&n) { Ok(Some(n as usize)) } else { Err("job slot: 1-12, a job name, or none".into()) };
    }
    JOBS.iter().position(|j| j.to_lowercase() == s).map(|i| Some(i + 1)).ok_or(format!("no job '{s}'; the game's jobs are {}", JOBS.join(", ")))
}

pub fn make_id(name: &str) -> String {
    let s: String = name.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|x| !x.is_empty()).collect::<Vec<_>>().join("-")
}

pub fn check_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > NAME_MAX {
        return Err(format!("job name: 1 to {NAME_MAX} characters"));
    }
    if n.chars().any(|c| c.is_control() || "{}\\".contains(c)) {
        return Err("job name: letters, digits, spaces and plain punctuation".into());
    }
    crate::textfmt::encode(n, false).map_err(|e| format!("job name: the game's font cannot show it ({e})"))?;
    Ok(n.to_string())
}

/// A start board with the two licenses every job's board has.
pub fn blank() -> Board {
    let mut b = Board { cells: vec![EMPTY; W * H] };
    b.set(11, 11, ESSENTIALS);
    b.set(11, 10, SECOND_BOARD);
    b
}

impl Job {
    /// The description of the job it started from, without the closing hint line.
    fn from_about(&self, g: &mut Game) -> Option<String> {
        let o = JOBS.iter().position(|x| *x == self.from)?;
        let t = original_about(g, "us", o + 1)?;
        let mut lines: Vec<&str> = t.split("\\n").collect();
        lines.pop();
        Some(lines.join("\n"))
    }
    fn json(&self) -> Value {
        let cells: Vec<Value> = (0..W * H).filter(|&i| self.board.cells[i] != EMPTY).map(|i| json!([i % W, i / W, self.board.cells[i]])).collect();
        json!({"format": "ffxii-job-1", "name": self.name, "from": self.from, "about": self.about, "replaces": self.slot, "game_id": self.extra, "width": W, "height": H, "cells": cells})
    }
    fn parse(id: &str, v: &Value) -> Result<Job, String> {
        let mut b = Board { cells: vec![EMPTY; W * H] };
        for c in v["cells"].as_array().ok_or(format!("job {id}: no cells"))? {
            match (c[0].as_u64(), c[1].as_u64(), c[2].as_u64()) {
                (Some(x), Some(y), Some(l)) if (x as usize) < W && (y as usize) < H && l < 0xFFFF => b.set(x as usize, y as usize, l as u16),
                _ => return Err(format!("job {id}: a cell is [x, y, license]")),
            }
        }
        Ok(Job {
            id: id.into(),
            name: v["name"].as_str().unwrap_or(id).into(),
            from: v["from"].as_str().unwrap_or("").into(),
            about: v["about"].as_str().unwrap_or("").into(),
            slot: v["replaces"].as_u64().map(|n| n as usize).filter(|n| (1..=12).contains(n)),
            extra: v["game_id"].as_u64().filter(|n| (EXTRA_FIRST as u64..=EXTRA_LAST as u64).contains(n)).map(|n| n as u8),
            board: b,
        })
    }
    pub fn info(&self) -> Value {
        json!({"job": self.id, "name": self.name, "from": self.from, "description": self.about, "replaces": self.slot, "replaces_name": self.slot.map(|n| JOBS[n - 1]),
            "game_id": if self.slot.is_none() { json!(self.extra) } else { Value::Null },
            "wheel_page": if self.slot.is_none() { json!(self.extra.map(|e| e / 12 + 1)) } else { Value::Null },
            "licenses": self.board.cells.iter().filter(|&&c| c != EMPTY).count(), "in_game": true})
    }
}

pub fn list(mods: &Mods, m: &str) -> Vec<Job> {
    let Ok(d) = mods.dir(m) else { return vec![] };
    let mut v: Vec<Job> = std::fs::read_dir(d.join("jobs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_stem()?.to_str()?.to_string();
            (p.extension()? == "json").then_some(())?;
            Job::parse(&id, &serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?).ok()
        })
        .collect();
    v.sort_by(|a, b| (a.slot.unwrap_or(99), &a.id).cmp(&(b.slot.unwrap_or(99), &b.id)));
    v
}

pub fn find(mods: &Mods, m: &str, key: &str) -> Result<Job, String> {
    let k = key.trim().to_lowercase();
    let v = list(mods, m);
    let names: Vec<String> = v.iter().map(|j| j.id.clone()).collect();
    v.into_iter().find(|j| j.id == k || j.name.to_lowercase() == k).ok_or(format!("mod '{m}' has no job '{key}' (it has: {})", if names.is_empty() { "none".into() } else { names.join(", ") }))
}

pub fn in_slot(mods: &Mods, m: &str, n: usize) -> Option<Job> {
    list(mods, m).into_iter().find(|j| j.slot == Some(n))
}

/// Write the job's record and its game files: those of its slot, or its extra job files.
pub fn save(g: &mut Game, mods: &Mods, m: &str, j: &mut Job) -> Result<Vec<String>, String> {
    if j.slot.is_none() && j.extra.is_none() {
        j.extra = Some(free_extra(mods, m)?);
    }
    let mut files = vec![mods.write_text(m, &format!("jobs/{}.json", j.id), &serde_json::to_string(&j.json()).map_err(|e| e.to_string())?)?.display().to_string()];
    let Some(n) = j.slot else {
        let e = j.extra.unwrap_or(EXTRA_FIRST);
        let about: Vec<&str> = j.about.lines().filter(|l| !l.trim().is_empty()).take(2).collect();
        let about = if about.is_empty() { j.from_about(g).unwrap_or_default() } else { about.join("\n") };
        files.push(mods.write_text(m, &format!("jobs/extra/{e}.txt"), &format!("{}\n{about}\n", j.name))?.display().to_string());
        let bytes = j.board.bytes(&g.read(&board::path("in", 1))?);
        let p = extra_dir(mods, m)?.join(format!("{e}.bin"));
        std::fs::write(&p, &bytes).map_err(|x| format!("{}: {x}", p.display()))?;
        files.push(p.display().to_string());
        return Ok(files);
    };
    if let Some(e) = j.extra {
        drop_extra(mods, m, e)?;
    }
    let bytes = j.board.bytes(&g.read(&board::path("in", n))?);
    for l in LANGS {
        files.push(mods.write_game_file(m, &board::path(l, n), &bytes)?.display().to_string());
    }
    for l in NAME_LANGS {
        if g.read(&menu_path(l)).is_ok() {
            files.push(mods.set_patch_lines(m, &menu_path(l), &[format!("s {} = {}", NAME_STRING + n, j.name)])?.display().to_string());
        }
        if let Some(t) = about_text(g, l, n, j) {
            files.push(mods.set_patch_lines(m, &about_path(l), &[format!("s {} = {t}", ABOUT_STRING + n)])?.display().to_string());
        }
    }
    Ok(files)
}

/// Give a slot back to the original job: drop its board files and name lines from the mod.
pub fn clear_slot(mods: &Mods, m: &str, n: usize) -> Result<(), String> {
    let d = mods.dir(m)?;
    for l in LANGS {
        let p = d.join("files").join(board::path(l, n));
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    for l in NAME_LANGS {
        mods.drop_patch_lines(m, &menu_path(l), &[format!("s {}", NAME_STRING + n)])?;
        mods.drop_patch_lines(m, &about_path(l), &[format!("s {}", ABOUT_STRING + n)])?;
    }
    Ok(())
}

pub fn delete(mods: &Mods, m: &str, j: &Job) -> Result<(), String> {
    if let Some(n) = j.slot {
        clear_slot(mods, m, n)?;
    } else if let Some(e) = j.extra {
        drop_extra(mods, m, e)?;
    }
    let p = mods.dir(m)?.join("jobs").join(format!("{}.json", j.id));
    std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn op(g: &mut Game, mods: &Mods, op: &str, a: &Value) -> Result<Value, String> {
    let m = a["mod"].as_str().filter(|x| !x.is_empty());
    let s = |k: &str| a[k].as_str().map(str::trim).filter(|x| !x.is_empty());
    if op == "jobs_list" {
        let jobs = m.map(|m| list(mods, m)).unwrap_or_default();
        let slots: Vec<Value> = (1..=12)
            .map(|n| {
                let c = jobs.iter().find(|j| j.slot == Some(n));
                json!({"slot": n, "original": JOBS[n - 1], "name": c.map(|c| c.name.as_str()).unwrap_or(JOBS[n - 1]), "job": c.map(|c| c.id.clone())})
            })
            .collect();
        return Ok(json!({"slots": slots, "jobs": jobs.iter().map(Job::info).collect::<Vec<_>>(), "wheel": wheel_all(mods), "note": "A custom job either takes the place of one of the 12 jobs (replaces 1-12) or is added beside them as a new job (replaces null), shown on later job wheel pages."}));
    }
    let m = m.ok_or(format!("{op}: 'mod' is required"))?;
    let mut bumped = None;
    let mut job = match op {
        "job_new" => {
            let name = check_name(s("name").ok_or("job_new: 'name' is required")?)?;
            let id = make_id(&name);
            if id.is_empty() {
                return Err("job_new: the name needs a letter or digit".into());
            }
            mods.ensure(m, None, Some("gameplay"), None)?;
            if list(mods, m).iter().any(|j| j.id == id) {
                return Err(format!("mod '{m}' already has a job '{id}'"));
            }
            let want = slot(&a["replaces"])?;
            let from = s("from").map(str::to_string).or_else(|| a["from"].as_u64().map(|n| n.to_string())).or(want.map(|n| n.to_string())).unwrap_or_else(|| "blank".into());
            let mut about = check_about(s("description").unwrap_or(""))?;
            let (b, label) = if from.eq_ignore_ascii_case("blank") {
                (blank(), "blank".to_string())
            } else if let Ok(j) = find(mods, m, &from) {
                if about.is_empty() {
                    about = j.about;
                }
                (j.board, j.name)
            } else {
                let n = slot(&json!(from))?.ok_or("job_new: from is blank, a job name or 1-12")?;
                let p = board::path("in", n);
                // This mod's own edits to that board carry over.
                let b = std::fs::read(mods.dir(m)?.join("files").join(&p)).ok().map(Ok).unwrap_or_else(|| g.read(&p))?;
                (Board::parse(&b)?, JOBS[n - 1].to_string())
            };
            let mut j = Job { id, name, from: label, about, slot: None, extra: None, board: b };
            bumped = place(g, mods, m, &mut j, want)?;
            j
        }
        "job_set" => {
            let mut j = find(mods, m, s("job").ok_or("job_set: 'job' is required")?)?;
            if let Some(n) = s("name") {
                j.name = check_name(n)?;
            }
            if let Some(t) = a["description"].as_str() {
                j.about = check_about(t)?;
            }
            if a.get("replaces").is_some() {
                let want = slot(&a["replaces"])?;
                bumped = place(g, mods, m, &mut j, want)?;
            }
            if let Some(n) = a.get("game_id").filter(|v| !v.is_null()) {
                let n = n.as_u64().filter(|n| (EXTRA_FIRST as u64..=EXTRA_LAST as u64).contains(n)).ok_or(format!("job_set: game_id is {EXTRA_FIRST}-{EXTRA_LAST} (page 2 sign 1 is 12)"))? as u8;
                if j.slot.is_some() {
                    return Err("job_set: only an added job (replaces null) has a place on the job wheel".into());
                }
                if ids_elsewhere(mods, m).contains(&n) || list(mods, m).iter().any(|o| o.id != j.id && o.extra == Some(n)) {
                    return Err(format!("job_set: game job {n} is already used by another added job"));
                }
                if let Some(old) = j.extra.filter(|&o| o != n) {
                    drop_extra(mods, m, old)?;
                }
                j.extra = Some(n);
            }
            j
        }
        "job_delete" => {
            let j = find(mods, m, s("job").ok_or("job_delete: 'job' is required")?)?;
            delete(mods, m, &j)?;
            return Ok(json!({"mod": m, "deleted": j.id, "restored": j.slot.map(|n| JOBS[n - 1])}));
        }
        _ => return Err(format!("unknown op {op}")),
    };
    let files = save(g, mods, m, &mut job)?;
    let mut v = job.info();
    v["mod"] = json!(m);
    v["files"] = json!(files);
    v["moved_out"] = json!(bumped);
    v["note"] = json!(match job.slot {
        Some(n) => format!("Takes the place of {} for everyone, in new and old saves. The job wheel keeps that job's zodiac art.", JOBS[n - 1]),
        None => format!("Added beside the 12 jobs as game job {}: the job wheel shows it on page {} (D-pad up/down).", job.extra.unwrap_or(EXTRA_FIRST), job.extra.unwrap_or(EXTRA_FIRST) / 12 + 1),
    });
    Ok(v)
}

/// Move a job to a slot (or out of one). A custom job already there is kept in the mod without a slot.
fn place(g: &mut Game, mods: &Mods, m: &str, j: &mut Job, want: Option<usize>) -> Result<Option<String>, String> {
    if j.slot == want {
        return Ok(None);
    }
    if let Some(n) = j.slot {
        clear_slot(mods, m, n)?;
    }
    let mut out = None;
    if let Some(mut o) = want.and_then(|n| in_slot(mods, m, n)) {
        o.slot = None;
        save(g, mods, m, &mut o)?;
        out = Some(o.id);
    }
    j.slot = want;
    Ok(out)
}

const ESSENTIALS: u16 = 31;
const SECOND_BOARD: u16 = 360;
