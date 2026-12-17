//! Rule set for the FFXII recomp mod folders (mod.ini, files/, patch/).
use crate::ini::{self, Ini, SettingKind};
use crate::patch::{self, Patch};
use crate::{walk, Cfg, Issue, Sev};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct Mod {
    pub dir: PathBuf,
    pub folder: String,
    pub id: String,
    pub ini: Ini,
}

pub fn discover(target: &Path) -> (Vec<Mod>, bool) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let single = target.join("mod.ini").is_file();
    if single {
        dirs.push(target.to_path_buf());
    } else if let Ok(rd) = std::fs::read_dir(target) {
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.join("mod.ini").is_file()).collect();
        v.sort();
        dirs = v;
    }
    let mut mods = Vec::new();
    for d in dirs {
        let text = std::fs::read(d.join("mod.ini")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let folder = d.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ini = ini::parse(&text);
        let id = if ini.has_id && !ini.id.is_empty() { ini.id.clone() } else { folder.clone() };
        mods.push(Mod { dir: d, folder, id, ini });
    }
    (mods, single)
}

fn find_cycle(n: usize, edges: &[(usize, usize)]) -> Option<Vec<usize>> {
    let mut adj = vec![Vec::new(); n];
    for &(a, b) in edges {
        adj[a].push(b);
    }
    fn dfs(u: usize, adj: &[Vec<usize>], st: &mut [u8], stack: &mut Vec<usize>) -> Option<Vec<usize>> {
        st[u] = 1;
        stack.push(u);
        for &v in &adj[u] {
            if st[v] == 1 {
                let p = stack.iter().position(|&x| x == v).unwrap();
                return Some(stack[p..].to_vec());
            }
            if st[v] == 0 {
                if let Some(c) = dfs(v, adj, st, stack) {
                    return Some(c);
                }
            }
        }
        stack.pop();
        st[u] = 2;
        None
    }
    let mut st = vec![0u8; n];
    for i in 0..n {
        if st[i] == 0 {
            if let Some(c) = dfs(i, &adj, &mut st, &mut Vec::new()) {
                return Some(c);
            }
        }
    }
    None
}

pub struct Stats {
    pub patch_files: usize,
    pub patch_lines_ok: usize,
}

pub fn check(target: &Path, cfg: &Cfg, out: &mut Vec<Issue>) -> (usize, bool, Stats) {
    let (mods, single) = discover(target);
    let mut stats = Stats { patch_files: 0, patch_lines_ok: 0 };
    let n = mods.len();
    let lower = |s: &str| s.to_lowercase();

    // Duplicate ids.
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
    for (i, m) in mods.iter().enumerate() {
        if let Some(&j) = by_id.get(&lower(&m.id)) {
            out.push(Issue::new(Sev::Error, "duplicate-id", &m.id, "mod.ini", 0, format!("id '{}' is also used by folder '{}'", m.id, mods[j].folder)));
        } else {
            by_id.insert(lower(&m.id), i);
        }
    }

    for m in &mods {
        let id = m.id.as_str();
        let iss = |sev, kind, line, msg: String| Issue::new(sev, kind, id, "mod.ini", line, msg);
        for (l, e) in &m.ini.errors {
            out.push(iss(Sev::Error, "ini", *l, e.clone()));
        }
        for (l, e) in &m.ini.warnings {
            out.push(iss(Sev::Warn, "ini", *l, e.clone()));
        }
        if !m.ini.has_id {
            out.push(iss(Sev::Warn, "ini-id", 0, format!("no id; the folder name '{}' is used", m.folder)));
        } else if m.ini.id.is_empty() || m.ini.id.contains(|c: char| c.is_whitespace() || c == ',' || c == '>' || c == '=') {
            out.push(iss(Sev::Error, "ini-id", 0, format!("id '{}' is empty or contains spaces, commas or '>='; relations cannot name it", m.ini.id)));
        }
        if !m.ini.has_name {
            out.push(iss(Sev::Warn, "ini-name", 0, "no name; the id is shown".into()));
        }
        if m.ini.version.is_empty() && n > 0 {
            out.push(iss(Sev::Warn, "ini-version", 0, "no version; other mods cannot require a minimum".into()));
        }
        // Declared files.
        for (key, list, exts) in [("scripts", &m.ini.scripts, &["luau", "lua"][..]), ("wasm", &m.ini.wasm, &["wasm"][..]), ("native", &m.ini.native, &["dll"][..])] {
            for f in list {
                let p = m.dir.join(f);
                if !p.is_file() {
                    out.push(iss(Sev::Error, "missing-file", 0, format!("{key} file '{f}' does not exist in the mod folder")));
                }
                let ext = Path::new(f).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !exts.contains(&ext.as_str()) {
                    out.push(iss(Sev::Warn, "file-extension", 0, format!("{key} file '{f}' does not end in .{}", exts.join(" or ."))));
                }
            }
            let mut seen = BTreeSet::new();
            for f in list {
                if !seen.insert(lower(f)) {
                    out.push(iss(Sev::Warn, "duplicate-entry", 0, format!("{key} lists '{f}' twice")));
                }
            }
        }
        // Settings.
        let mut keys = BTreeSet::new();
        for s in &m.ini.settings {
            if !keys.insert(lower(&s.key)) {
                out.push(iss(Sev::Error, "setting", s.line, format!("setting key '{}' declared twice", s.key)));
            }
            for note in &s.notes {
                out.push(iss(Sev::Warn, "setting", s.line, format!("{}: {note}", s.key)));
            }
            if let SettingKind::Choice(c) = &s.kind {
                let mut u = BTreeSet::new();
                if c.iter().any(|x| !u.insert(x.clone())) {
                    out.push(iss(Sev::Warn, "setting", s.line, format!("{}: choice list has repeated entries", s.key)));
                }
            }
        }
        if m.dir.join("settings.ini").is_file() {
            let t = std::fs::read_to_string(m.dir.join("settings.ini")).unwrap_or_default();
            for (i, l) in t.lines().enumerate() {
                let l = l.trim();
                if l.is_empty() || l.starts_with('#') || l.starts_with(';') {
                    continue;
                }
                match l.split_once('=') {
                    None => out.push(Issue::new(Sev::Warn, "settings-ini", id, "settings.ini", i + 1, "expected key = value".into())),
                    Some((k, _)) if !keys.contains(&lower(k.trim())) => out.push(Issue::new(Sev::Warn, "settings-ini", id, "settings.ini", i + 1, format!("'{}' is not a declared setting", k.trim()))),
                    _ => {}
                }
            }
        }
    }

    // Relations across mods (only meaningful with the whole root).
    if !single {
        for (i, m) in mods.iter().enumerate() {
            let id = m.id.as_str();
            let iss = |sev, kind, msg: String| Issue::new(sev, kind, id, "mod.ini", 0, msg);
            let me = lower(&m.id);
            let mut rel = |name: &str, list: &[String], sev_missing: Sev| {
                for r in list {
                    if lower(r) == me {
                        out.push(iss(Sev::Error, "self-reference", format!("{name} names the mod itself")));
                    } else if !by_id.contains_key(&lower(r)) {
                        let (kind, extra) = if name == "patches" { ("patch-inactive", "; the patch stays off") } else { ("missing-id", "") };
                        out.push(iss(sev_missing, kind, format!("{name} names '{r}', which is not installed{extra}")));
                    }
                }
            };
            let req_ids: Vec<String> = m.ini.requires.iter().map(|r| r.0.clone()).collect();
            rel("requires", &req_ids, Sev::Error);
            rel("conflicts", &m.ini.conflicts, Sev::Warn);
            rel("load_after", &m.ini.load_after, Sev::Warn);
            rel("load_before", &m.ini.load_before, Sev::Warn);
            rel("patches", &m.ini.patches, Sev::Warn);
            for (rid, min) in &m.ini.requires {
                if let Some(&j) = by_id.get(&lower(rid)) {
                    if !min.is_empty() && ini::compare_versions(&mods[j].ini.version, min) < 0 {
                        out.push(iss(Sev::Error, "requires-version", format!("requires {rid}>={min} but {rid} is version '{}'; this mod is turned off", mods[j].ini.version)));
                    }
                    if m.ini.conflicts.iter().any(|c| lower(c) == lower(rid)) {
                        out.push(iss(Sev::Error, "requires-conflict", format!("both requires and conflicts name '{rid}'")));
                    }
                }
            }
            let _ = i;
        }
        let idx = |s: &str| by_id.get(&lower(s)).copied();
        // requires cycle
        let mut req_edges = Vec::new();
        for (i, m) in mods.iter().enumerate() {
            for (r, _) in &m.ini.requires {
                if let Some(j) = idx(r) {
                    if j != i {
                        req_edges.push((i, j));
                    }
                }
            }
        }
        if let Some(c) = find_cycle(n, &req_edges) {
            let names: Vec<&str> = c.iter().map(|&i| mods[i].id.as_str()).collect();
            out.push(Issue::new(Sev::Warn, "requires-cycle", names[0], "mod.ini", 0, format!("requires cycle {} -> {}; the mods only work if all are enabled together", names.join(" -> "), names[0])));
        }
        // order cycle: edge above -> below
        let mut ord = Vec::new();
        for (i, m) in mods.iter().enumerate() {
            for a in m.ini.load_after.iter().chain(m.ini.patches.iter()) {
                if let Some(j) = idx(a) {
                    if j != i {
                        ord.push((i, j));
                    }
                }
            }
            for b in &m.ini.load_before {
                if let Some(j) = idx(b) {
                    if j != i {
                        ord.push((j, i));
                    }
                }
            }
        }
        if let Some(c) = find_cycle(n, &ord) {
            let names: Vec<&str> = c.iter().map(|&i| mods[i].id.as_str()).collect();
            out.push(Issue::new(Sev::Error, "order-cycle", names[0], "mod.ini", 0, format!("load_after/load_before/patches form a cycle {} -> {}; the engine ignores those lines", names.join(" -> "), names[0])));
        }
    }

    // Patches and replacement files.
    let mut file_owners: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut patches: BTreeMap<String, Vec<(usize, Patch)>> = BTreeMap::new();
    let mut locs: BTreeMap<(usize, String), (PathBuf, String)> = BTreeMap::new();
    let mut non_txt: Vec<(usize, PathBuf, String)> = Vec::new();
    let mut referenced: BTreeSet<PathBuf> = BTreeSet::new();
    for (i, m) in mods.iter().enumerate() {
        for f in walk(&m.dir.join("files")) {
            let rel = f.strip_prefix(m.dir.join("files")).unwrap_or(&f).to_string_lossy().replace('\\', "/").to_lowercase();
            file_owners.entry(rel).or_default().push(i);
        }
        let pdir = m.dir.join("patch");
        for f in walk(&pdir) {
            let rel = f.strip_prefix(&pdir).unwrap_or(&f).to_string_lossy().replace('\\', "/");
            let shown = format!("patch/{rel}");
            let id = m.id.as_str();
            if !rel.to_lowercase().ends_with(".txt") {
                non_txt.push((i, f.clone(), shown));
                continue;
            }
            let arch = rel[..rel.len() - 4].to_lowercase();
            stats.patch_files += 1;
            if let Some(list) = &cfg.archive_list {
                if !list.contains(&arch) {
                    out.push(Issue::new(Sev::Error, "patch-target", id, &shown, 0, format!("'{arch}' is not in the archive list")));
                }
            }
            let bytes = std::fs::read(&f).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            let p = patch::parse_patch(&text);
            for (l, e) in &p.errors {
                out.push(Issue::new(Sev::Error, "patch-line", id, &shown, *l, e.clone()));
            }
            for (_, _, sf) in &p.section_files {
                referenced.insert(f.parent().unwrap_or(Path::new(".")).join(sf));
            }
            locs.insert((i, arch.clone()), (f.clone(), shown.clone()));
            patches.entry(arch).or_default().push((i, p));
        }
    }
    for (arch, list) in &patches {
        let all: BTreeSet<String> = list.iter().flat_map(|(_, p)| p.add_records.keys().cloned()).collect();
        for (mi, p) in list {
            let (f, shown) = &locs[&(*mi, arch.clone())];
            check_patch(p, arch, f, &mods[*mi], shown, cfg, &all, out);
        }
    }
    for (mi, f, shown) in non_txt {
        if !referenced.contains(&f) {
            out.push(Issue::new(Sev::Warn, "patch-file", &mods[mi].id, &shown, 0, "patch files end in .txt; this one is ignored (and no section line names it)".into()));
        }
    }
    // Same replacement file in several mods at equal priority.
    for (path, owners) in &file_owners {
        if owners.len() > 1 {
            let mut pr: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
            for &o in owners {
                pr.entry(mods[o].ini.priority).or_default().push(o);
            }
            for (p, v) in pr {
                if v.len() > 1 {
                    let names: Vec<&str> = v.iter().map(|&i| mods[i].id.as_str()).collect();
                    out.push(Issue::new(Sev::Warn, "file-overlap", names[0], &format!("files/{path}"), 0, format!("replaced by {} at the same priority {p}; the smaller id wins. Give one a higher priority or a patch mod", names.join(", "))));
                }
            }
        }
    }
    // Cross-mod patch overlaps.
    for (arch, list) in &patches {
        if list.len() < 2 {
            continue;
        }
        let mut add_s: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        let mut add_r: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut strs: BTreeMap<&str, Vec<(usize, &str)>> = BTreeMap::new();
        let mut fields: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
        for (mi, p) in list {
            for (_, j) in &p.add_strings {
                add_s.entry(*j).or_default().push(*mi);
            }
            for k in p.add_records.keys() {
                add_r.entry(k.as_str()).or_default().push(*mi);
            }
            for (k, (_, t)) in &p.strings {
                if !k.starts_with("a ") {
                    strs.entry(k.as_str()).or_default().push((*mi, t.as_str()));
                }
            }
            for o in p.ops.iter().filter(|o| o.op == "=") {
                fields.entry(format!("{} {:#X}", o.record, o.offset)).or_default().push((*mi, o.value.clone()));
            }
        }
        let shown = format!("patch/{arch}.txt");
        for (j, v) in add_s {
            if v.len() > 1 {
                let names: Vec<&str> = v.iter().map(|&i| mods[i].id.as_str()).collect();
                out.push(Issue::new(Sev::Error, "add-s-collision", names[0], &shown, 0, format!("'add s {j}' is claimed by {}; both want the same new string index", names.join(", "))));
            }
        }
        for (k, v) in add_r {
            if v.len() > 1 {
                let names: Vec<&str> = v.iter().map(|&i| mods[i].id.as_str()).collect();
                out.push(Issue::new(Sev::Error, "add-record-collision", names[0], &shown, 0, format!("record '{k}' is added by {}", names.join(", "))));
            }
        }
        for (k, v) in strs {
            if v.len() > 1 && v.iter().any(|x| x.1 != v[0].1) {
                let names: Vec<&str> = v.iter().map(|x| mods[x.0].id.as_str()).collect();
                out.push(Issue::new(Sev::Warn, "string-overlap", names[0], &shown, 0, format!("string '{k}' is set to different text by {} (needs a patch mod or priority)", names.join(", "))));
            }
        }
        for (k, v) in fields {
            if v.len() > 1 && v.iter().any(|x| x.1 != v[0].1) {
                let names: Vec<&str> = v.iter().map(|x| mods[x.0].id.as_str()).collect();
                out.push(Issue::new(Sev::Warn, "field-overlap", names[0], &shown, 0, format!("field '{k}' is set to different values by {} (needs a patch mod or priority)", names.join(", "))));
            }
        }
    }
    (n, single, stats)
}

fn check_patch(p: &Patch, arch: &str, file: &Path, m: &Mod, shown: &str, cfg: &Cfg, all_added: &BTreeSet<String>, out: &mut Vec<Issue>) {
    let id = m.id.as_str();
    let base = arch.rsplit('/').next().unwrap_or(arch);
    let mut e = |kind: &'static str, line: usize, msg: String| out.push(Issue::new(Sev::Error, kind, id, shown, line, msg));
    for (l, k) in &p.sections {
        if *k > 27 {
            e("section-range", *l, format!("section {k} is outside 0-27"));
        }
    }
    for (l, k, path) in &p.section_files {
        if *k > 27 {
            e("section-range", *l, format!("section {k} is outside 0-27"));
        }
        let dir = file.parent().unwrap_or(Path::new("."));
        if path.contains("..") || !dir.join(path).is_file() {
            e("missing-file", *l, format!("section file '{path}' does not exist beside the patch"));
        }
    }
    let added: BTreeSet<&str> = p.add_records.keys().map(|s| s.as_str()).collect();
    let table_info = |table: &str| cfg.tables.get(&format!("{base}|{}", table.trim()));
    let mut check_rec = |line: usize, key: &str, what: &str, e: &mut dyn FnMut(&'static str, usize, String)| {
        let Some((table, rid)) = patch::split_record_key(key) else { return };
        if let Ok(n) = rid.parse::<u64>() {
            if let Some(t) = table_info(&table) {
                if n >= t.records {
                    e("missing-record", line, format!("{what} record {n} of '{}' but the table has {} records (0-{})", table.trim(), t.records, t.records.saturating_sub(1)));
                }
            }
        } else if !added.contains(key) && !all_added.contains(key) {
            e("missing-record", line, format!("{what} record '{rid}' which this patch does not add (add it with 'add {key} = r <i>')"));
        }
    };
    for o in &p.ops {
        check_rec(o.line, &o.record, "changes", &mut e);
        if let Some((table, _)) = patch::split_record_key(&o.record) {
            if let Some(t) = table_info(&table) {
                if t.size > 0 && o.offset + o.width > t.size {
                    e("field-range", o.line, format!("offset {:#X}+{} runs past the {}-byte record of '{}'", o.offset, o.width, t.size, table.trim()));
                }
            }
        }
    }
    for (l, k) in &p.removes {
        check_rec(*l, k, "removes", &mut e);
    }
    for (l, k) in &p.string_removes {
        string_index(k, *l, base, cfg, &mut e);
    }
    for (k, (l, _)) in &p.strings {
        if !k.starts_with("a ") {
            string_index(k, *l, base, cfg, &mut e);
        }
    }
}

fn string_index(key: &str, line: usize, base: &str, cfg: &Cfg, e: &mut dyn FnMut(&'static str, usize, String)) {
    let w: Vec<&str> = key.split_whitespace().collect();
    let (prefix, rest) = if w.len() > 2 && w[0] == "p" { (format!("p {}", w[1]), &w[2..]) } else { (String::new(), &w[..]) };
    if rest.len() == 2 && rest[0] == "s" {
        if let (Some(&c), Ok(n)) = (cfg.strings.get(&format!("{base}|{prefix}")), rest[1].parse::<u64>()) {
            if n >= c {
                e("missing-string", line, format!("string {n} but the file has {c} strings (use 'add s {n}' to append)"));
            }
        }
    }
}
