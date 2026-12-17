//! JSON corpus of failing trials: one file per (function, seed, trial).
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub va: u64,
    pub seed: u64,
    pub trial: u64,
    pub why: String,
    pub input_rcx: String,
    pub known: bool,
    pub harness: String,
    pub found_at: u64,
    /// Result of the last replay: "", "still-fails", "fixed", "not-run".
    pub last_replay: String,
}

impl Entry {
    pub fn id(&self) -> String {
        format!("{:08X}-s{}-t{}", self.va, self.seed, self.trial)
    }
    pub fn to_json(&self) -> Value {
        json!({"id": self.id(), "va": format!("{:08X}", self.va), "seed": self.seed, "trial": self.trial,
               "why": self.why, "input_rcx": self.input_rcx, "known": self.known,
               "harness": self.harness, "found_at": self.found_at, "last_replay": self.last_replay})
    }
    pub fn from_json(v: &Value) -> Option<Entry> {
        Some(Entry {
            va: u64::from_str_radix(v["va"].as_str()?, 16).ok()?,
            seed: v["seed"].as_u64()?,
            trial: v["trial"].as_u64()?,
            why: v["why"].as_str()?.to_string(),
            input_rcx: v["input_rcx"].as_str().unwrap_or("").to_string(),
            known: v["known"].as_bool().unwrap_or(false),
            harness: v["harness"].as_str().unwrap_or("").to_string(),
            found_at: v["found_at"].as_u64().unwrap_or(0),
            last_replay: v["last_replay"].as_str().unwrap_or("").to_string(),
        })
    }
}

fn path_of(dir: &Path, e: &Entry) -> PathBuf {
    dir.join(format!("{}.json", e.id()))
}

/// Writes the entry; returns true when it was not in the corpus before.
pub fn store(dir: &Path, e: &Entry) -> Result<bool, String> {
    std::fs::create_dir_all(dir).map_err(|x| format!("{}: {x}", dir.display()))?;
    let p = path_of(dir, e);
    if p.exists() {
        return Ok(false); // keep the first sighting (and its replay history)
    }
    let t = serde_json::to_string_pretty(&e.to_json()).map_err(|x| x.to_string())?;
    std::fs::write(&p, t).map_err(|x| format!("{}: {x}", p.display()))?;
    Ok(true)
}

pub fn update(dir: &Path, e: &Entry) -> Result<(), String> {
    let p = path_of(dir, e);
    let t = serde_json::to_string_pretty(&e.to_json()).map_err(|x| x.to_string())?;
    std::fs::write(&p, t).map_err(|x| format!("{}: {x}", p.display()))
}

/// All entries, sorted by id. A missing folder is an empty corpus; an unreadable file is an error.
pub fn load(dir: &Path) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    for f in rd.flatten() {
        let p = f.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let v: Value = serde_json::from_str(&t).map_err(|e| format!("{}: {e}", p.display()))?;
        out.push(Entry::from_json(&v).ok_or_else(|| format!("{}: not a corpus entry", p.display()))?);
    }
    out.sort_by_key(|e| e.id());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(va: u64, seed: u64, trial: u64) -> Entry {
        Entry { va, seed, trial, why: "rax lifted 5 native 6".into(), input_rcx: "3100040".into(), known: false, harness: "h.exe".into(), found_at: 1, last_replay: String::new() }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gtx-of-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn store_load_roundtrip_and_dedup() {
        let d = tmp("corpus");
        let e = entry(0x2FEF30, 9, 17);
        assert_eq!(e.id(), "002FEF30-s9-t17");
        assert!(store(&d, &e).unwrap());
        assert!(!store(&d, &e).unwrap(), "same trial is not new twice");
        assert!(store(&d, &entry(0x2FEF30, 9, 18)).unwrap());
        let all = load(&d).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], e);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn update_keeps_replay_result_and_missing_dir_is_empty() {
        let d = tmp("update");
        assert!(load(&d).unwrap().is_empty());
        let mut e = entry(1, 2, 3);
        store(&d, &e).unwrap();
        e.last_replay = "fixed".into();
        update(&d, &e).unwrap();
        assert_eq!(load(&d).unwrap()[0].last_replay, "fixed");
        assert!(!store(&d, &entry(1, 2, 3)).unwrap(), "a second sighting must not wipe the replay history");
        assert_eq!(load(&d).unwrap()[0].last_replay, "fixed");
        let _ = std::fs::remove_dir_all(&d);
    }
}
