//! Suite files and the story-stage generator.
//!
//! Suite: `{"name":..,"game":"adapter.json","stages":[{"id":"s100","scenario":"s100.json","tags":["story"]}]}`
//! Scenario paths are relative to the suite file. Stage ids are plain ids (map codes), never story text.
use crate::model::{Stage, Suite};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn parse(text: &str) -> Result<Suite, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("suite: {e}"))?;
    let name = v["name"].as_str().ok_or("suite: missing \"name\"")?.to_string();
    let mut stages: Vec<Stage> = Vec::new();
    for s in v["stages"].as_array().ok_or("suite: missing \"stages\"")? {
        let id = s["id"].as_str().ok_or("stage without \"id\"")?.to_string();
        let sc = s["scenario"].as_str().ok_or(format!("stage {id}: missing \"scenario\""))?.to_string();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
            return Err(format!("stage id {id:?}: use letters, digits, - _ ."));
        }
        if stages.iter().any(|x| x.id == id) {
            return Err(format!("duplicate stage id {id}"));
        }
        let tags = s["tags"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        stages.push(Stage { id, scenario: sc, tags });
    }
    if stages.is_empty() {
        return Err("suite has no stages".into());
    }
    Ok(Suite { name, game: v["game"].as_str().map(String::from), stages })
}

pub fn load(path: &Path) -> Result<Suite, String> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&t)
}

/// Rows of a storyrun `mapstages.tsv` (value, previous value, map, script name): (story, map hex).
/// Rows with `-` as the map are skipped.
pub fn parse_mapstages(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 4 || c[2] == "-" || !c[0].chars().all(|x| x.is_ascii_digit()) {
                return None;
            }
            Some((c[0].to_string(), c[2].trim_start_matches("0x").trim_start_matches("0X").to_string(), c[3].to_string()))
        })
        .collect()
}

/// Write one scenario per stage plus `suite.json` into `out`. `template` is a scenario with a
/// `ffxii` block; each stage copies it with its own name, map and secs. The map script name is used
/// only as the stage tag (it is a file name, not story text).
pub fn gen_story(rows: &[(String, String, String)], template: &Value, secs: u64, game: Option<&str>, out: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut stages = Vec::new();
    for (story, map, script) in rows {
        let id = format!("story-{story}");
        let mut sc = template.clone();
        sc["name"] = json!(id);
        sc["secs"] = json!(secs);
        sc["ffxii"]["map"] = json!(format!("{}", map.to_uppercase()));
        sc["ffxii"]["quick"] = json!(true);
        std::fs::write(out.join(format!("{id}.json")), serde_json::to_string_pretty(&sc).unwrap()).map_err(|e| e.to_string())?;
        stages.push(json!({"id": id, "scenario": format!("{id}.json"), "tags": ["story", script]}));
    }
    let mut s = json!({"name": "story-stages", "stages": stages});
    if let Some(g) = game {
        s["game"] = json!(g);
    }
    let p = out.join("suite.json");
    std::fs::write(&p, serde_json::to_string_pretty(&s).unwrap()).map_err(|e| e.to_string())?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_and_rejects() {
        let s = parse(r#"{"name":"x","stages":[{"id":"a","scenario":"a.json"},{"id":"b","scenario":"b.json","tags":["t"]}]}"#).unwrap();
        assert_eq!(s.stages.len(), 2);
        assert_eq!(s.stages[1].tags, vec!["t"]);
        assert!(parse(r#"{"name":"x","stages":[]}"#).is_err());
        assert!(parse(r#"{"name":"x","stages":[{"id":"a","scenario":"a"},{"id":"a","scenario":"b"}]}"#).is_err());
        assert!(parse(r#"{"name":"x","stages":[{"id":"a b","scenario":"a"}]}"#).is_err());
        assert!(parse("{").is_err());
    }
    #[test]
    fn mapstages_rows() {
        let r = parse_mapstages("100\t\t0x38E\trbn_y01\n125\t120\t-\t-\nbad\n105\t100\t0x121\trbn_a01\n");
        assert_eq!(r, vec![("100".into(), "38E".into(), "rbn_y01".into()), ("105".into(), "121".into(), "rbn_a01".into())]);
    }
    #[test]
    fn generator_writes_files() {
        let d = std::env::temp_dir().join(format!("gtx-farm-gen-{}", std::process::id()));
        let t = json!({"name":"t","driver":"ffxii","secs":1,"ffxii":{"port":7790},"checks":[{"type":"no_fatal"}]});
        let p = gen_story(&[("100".into(), "38E".into(), "rbn_y01".into())], &t, 90, Some("g.json"), &d).unwrap();
        let s = load(&p).unwrap();
        assert_eq!(s.stages[0].id, "story-100");
        let sc: Value = serde_json::from_str(&std::fs::read_to_string(d.join("story-100.json")).unwrap()).unwrap();
        assert_eq!(sc["ffxii"]["map"], "38E");
        assert_eq!(sc["secs"], 90);
        std::fs::remove_dir_all(&d).ok();
    }
}
