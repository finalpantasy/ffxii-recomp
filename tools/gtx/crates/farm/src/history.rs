//! History store: `<store>/runs/<id>.json` per run, `<store>/baseline.txt` for a pinned baseline run id,
//! `<store>/evidence/<run>/<stage>` for scenario evidence. Keep the store outside git (it holds game-derived frames and logs).
use crate::model::Run;
use std::path::{Path, PathBuf};

pub fn default_store(suite: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("gtx-farm").join(suite)
}

pub fn save(store: &Path, run: &Run) -> Result<PathBuf, String> {
    let d = store.join("runs");
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    let p = d.join(format!("{}.json", run.id));
    std::fs::write(&p, serde_json::to_string_pretty(&run.to_json()).unwrap()).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p)
}

/// All runs, oldest first.
pub fn load_all(store: &Path) -> Vec<Run> {
    let mut v: Vec<Run> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(store.join("runs")) {
        for e in rd.flatten() {
            if let Ok(t) = std::fs::read_to_string(e.path()) {
                if let Ok(j) = serde_json::from_str(&t) {
                    v.push(Run::from_json(&j));
                }
            }
        }
    }
    v.sort_by(|a, b| (a.started, &a.id).cmp(&(b.started, &b.id)));
    v
}

pub fn pinned(store: &Path) -> Option<String> {
    std::fs::read_to_string(store.join("baseline.txt")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn pin(store: &Path, run_id: &str) -> Result<(), String> {
    if !load_all(store).iter().any(|r| r.id == run_id) {
        return Err(format!("no run {run_id} in {}", store.display()));
    }
    std::fs::create_dir_all(store).map_err(|e| e.to_string())?;
    std::fs::write(store.join("baseline.txt"), run_id).map_err(|e| e.to_string())
}

/// Baseline runs for a stage: the clean single runs of the pinned run, else of the newest earlier run that
/// passed it, plus those of older passing runs of the same build (they only add to the known spread and
/// stillness). A failing, skipped or noisy run never becomes the yardstick. `prior` is oldest first.
pub fn baseline_for<'a>(prior: &'a [Run], pinned: Option<&str>, stage: &str) -> Vec<&'a crate::model::StageResult> {
    let usable = |s: &'a crate::model::StageResult| s.clean().into_iter().filter(|r| r.status == "pass").collect::<Vec<_>>();
    if let Some(p) = pinned {
        return prior.iter().find(|r| r.id == p).and_then(|r| r.get(stage)).map(usable).unwrap_or_default();
    }
    let mut out = vec![];
    let mut build: Option<&str> = None;
    for run in prior.iter().rev() {
        if build.map_or(false, |b| b != run.build) {
            continue;
        }
        let Some(s) = run.get(stage).filter(|s| s.status == "pass") else { continue };
        let got = usable(s);
        if !got.is_empty() {
            build.get_or_insert(&run.build);
            out.extend(got);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StageResult;
    fn run(id: &str, t: u64, st: &str, status: &str) -> Run {
        Run { id: id.into(), started: t, stages: vec![StageResult { id: st.into(), status: status.into(), ..Default::default() }], ..Default::default() }
    }
    #[test]
    fn roundtrip_order_and_baseline() {
        let d = std::env::temp_dir().join(format!("gtx-farm-hist-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        for r in [run("r2", 20, "a", "fail"), run("r1", 10, "a", "pass"), run("r3", 30, "a", "skipped")] {
            save(&d, &r).unwrap();
        }
        let all = load_all(&d);
        assert_eq!(all.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["r1", "r2", "r3"]);
        assert_eq!(baseline_for(&all, None, "a").len(), 1);
        pin(&d, "r2").unwrap();
        assert_eq!(pinned(&d).as_deref(), Some("r2"));
        assert!(baseline_for(&all, pinned(&d).as_deref(), "a").is_empty(), "a failed pinned run is no yardstick");
        assert!(pin(&d, "nope").is_err());
        assert!(baseline_for(&all, None, "zzz").is_empty());
        let mut noisy = run("r4", 40, "a", "pass");
        noisy.stages[0].noisy = true;
        assert_eq!(baseline_for(&[noisy], None, "a").len(), 0);
        std::fs::remove_dir_all(&d).ok();
    }
}
