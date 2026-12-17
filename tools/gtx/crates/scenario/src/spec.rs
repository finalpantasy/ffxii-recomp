//! Scenario file parsing. A scenario is JSON; see README.md for the fields.
use serde_json::Value;
use std::collections::BTreeMap;

pub const MAX_SECS: u64 = 540; // plus launch overhead stays under the 10 minute cap

#[derive(Debug, Clone, PartialEq)]
pub enum Check {
    /// No fatal marker in the log (default marker: "FATAL").
    NoFatal { patterns: Vec<String> },
    /// Minimum fps over `window` second windows, after `after` seconds.
    FpsFloor { min: f64, window: f64, after: f64 },
    /// The game reported being in the field (FFXII: the quickstart log line), optionally by `within` seconds.
    FieldReached { within: Option<f64> },
    LogContains { text: String },
    LogAbsent { text: String },
    ExitCode { expect: i32 },
    /// At least `min` frames presented during the run.
    FramesMin { min: u64 },
    /// A probe (Lua on the dev port, or a command) whose output must match.
    Probe {
        lua: Option<String>,
        cmd: Option<Vec<String>>,
        equals: Option<String>,
        contains: Option<String>,
        min: Option<f64>,
        max: Option<f64>,
    },
    /// FNV-1a 64 of the last shot's pixels; with no `expect` the hash is only recorded.
    FrameHash { expect: Option<String> },
    /// Mean absolute difference (0..1) of the last shot against a reference PPM.
    ImageDiff { reference: String, max_mean_diff: f64 },
}

impl Check {
    pub fn kind(&self) -> &'static str {
        match self {
            Check::NoFatal { .. } => "no_fatal",
            Check::FpsFloor { .. } => "fps_floor",
            Check::FieldReached { .. } => "field_reached",
            Check::LogContains { .. } => "log_contains",
            Check::LogAbsent { .. } => "log_absent",
            Check::ExitCode { .. } => "exit_code",
            Check::FramesMin { .. } => "frames_min",
            Check::Probe { .. } => "probe",
            Check::FrameHash { .. } => "frame_hash",
            Check::ImageDiff { .. } => "image_diff",
        }
    }
    pub fn needs_shot(&self) -> bool {
        matches!(self, Check::FrameHash { .. } | Check::ImageDiff { .. })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Launch {
    pub cmd: Vec<String>,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Ffxii {
    pub exe: Option<String>,
    pub game_dir: Option<String>,
    pub data: Option<String>,
    pub dev_tool: Option<String>,
    pub port: u16,
    pub quick: bool,
    pub map: Option<String>,
    pub keep_settings: bool,
}

#[derive(Debug, Clone)]
pub struct Scenario {
    pub name: String,
    pub driver: String,
    pub secs: u64,
    pub env: BTreeMap<String, String>,
    pub launch: Launch,
    pub ffxii: Ffxii,
    pub checks: Vec<(String, Check)>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().map(|x| x.to_string())
}
fn f(v: &Value, k: &str) -> Option<f64> {
    v[k].as_f64()
}
fn strs(v: &Value) -> Option<Vec<String>> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
}

pub fn parse_check(v: &Value) -> Result<Check, String> {
    let t = v["type"].as_str().ok_or("check without \"type\"")?;
    let need = |k: &str| s(v, k).ok_or(format!("{t}: missing \"{k}\""));
    Ok(match t {
        "no_fatal" => Check::NoFatal { patterns: strs(&v["patterns"]).unwrap_or_else(|| vec!["FATAL".into()]) },
        "fps_floor" => Check::FpsFloor {
            min: f(v, "min").ok_or("fps_floor: missing \"min\"")?,
            window: f(v, "window").unwrap_or(5.0),
            after: f(v, "after").unwrap_or(0.0),
        },
        "field_reached" => Check::FieldReached { within: f(v, "within") },
        "log_contains" => Check::LogContains { text: need("text")? },
        "log_absent" => Check::LogAbsent { text: need("text")? },
        "exit_code" => Check::ExitCode { expect: v["expect"].as_i64().unwrap_or(0) as i32 },
        "frames_min" => Check::FramesMin { min: v["min"].as_u64().ok_or("frames_min: missing \"min\"")? },
        "probe" => {
            let (lua, cmd, equals, contains, min, max) =
                (s(v, "lua"), strs(&v["cmd"]), s(v, "equals"), s(v, "contains"), f(v, "min"), f(v, "max"));
            if lua.is_none() && cmd.is_none() {
                return Err("probe: needs \"lua\" or \"cmd\"".into());
            }
            if equals.is_none() && contains.is_none() && min.is_none() && max.is_none() {
                return Err("probe: needs one of equals, contains, min, max".into());
            }
            Check::Probe { lua, cmd, equals, contains, min, max }
        }
        "frame_hash" => Check::FrameHash { expect: s(v, "expect").map(|h| h.to_lowercase()) },
        "image_diff" => Check::ImageDiff { reference: need("reference")?, max_mean_diff: f(v, "max_mean_diff").unwrap_or(0.02) },
        other => return Err(format!("unknown check type \"{other}\"")),
    })
}

/// Parses a scenario. `defaults` fills unset FFXII paths (from the adapter file).
pub fn parse(text: &str, defaults: &dyn Fn(&str) -> Option<String>) -> Result<Scenario, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("scenario JSON: {e}"))?;
    let name = s(&v, "name").ok_or("scenario needs \"name\"")?;
    let driver = s(&v, "driver").unwrap_or_else(|| "ffxii".into());
    if driver != "ffxii" && driver != "command" {
        return Err(format!("unknown driver \"{driver}\" (ffxii, command)"));
    }
    let secs = v["secs"].as_u64().ok_or("scenario needs \"secs\" (run length)")?;
    if secs == 0 || secs > MAX_SECS {
        return Err(format!("secs must be 1..={MAX_SECS} (games run at most 10 minutes including launch)"));
    }
    let mut env = BTreeMap::new();
    if let Some(o) = v["env"].as_object() {
        for (k, x) in o {
            env.insert(k.clone(), x.as_str().map(String::from).unwrap_or_else(|| x.to_string()));
        }
    }
    let launch = Launch { cmd: strs(&v["launch"]["cmd"]).unwrap_or_default(), cwd: s(&v["launch"], "cwd") };
    if driver == "command" && launch.cmd.is_empty() {
        return Err("driver command needs launch.cmd".into());
    }
    let ff = &v["ffxii"];
    let pick = |k: &str| s(ff, k).or_else(|| defaults(k));
    let ffxii = Ffxii {
        exe: pick("exe"),
        game_dir: pick("game_dir"),
        data: pick("data"),
        dev_tool: pick("dev_tool"),
        port: ff["port"].as_u64().unwrap_or(7750) as u16,
        quick: ff["quick"].as_bool().unwrap_or(false) || ff["map"].is_string(),
        map: s(ff, "map"),
        keep_settings: ff["keep_settings"].as_bool().unwrap_or(false),
    };
    if let Some(m) = &ffxii.map {
        let (h, e) = m.split_once(':').unwrap_or((m, "0"));
        let hex = !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit());
        let ent = !e.is_empty() && e.chars().all(|c| c.is_ascii_digit());
        if !hex || !ent {
            return Err(format!("ffxii.map \"{m}\" is not HEX[:ENT]"));
        }
    }
    let arr = v["checks"].as_array().ok_or("scenario needs a \"checks\" list")?;
    let mut checks = Vec::new();
    for (i, c) in arr.iter().enumerate() {
        let ck = parse_check(c).map_err(|e| format!("checks[{i}]: {e}"))?;
        checks.push((c["id"].as_str().map(String::from).unwrap_or_else(|| format!("{}-{}", ck.kind(), i)), ck));
    }
    if checks.is_empty() {
        return Err("checks is empty".into());
    }
    Ok(Scenario { name, driver, secs, env, launch, ffxii, checks })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn none(_: &str) -> Option<String> {
        None
    }
    #[test]
    fn parses_full_scenario() {
        let t = r#"{"name":"a","secs":60,"ffxii":{"map":"1BF:2","port":7751},
          "checks":[{"type":"no_fatal"},{"type":"fps_floor","min":55},{"type":"field_reached","within":40},
                    {"type":"probe","lua":"return 1","equals":"1","id":"p"},{"type":"image_diff","reference":"r.ppm"}]}"#;
        let s = parse(t, &none).unwrap();
        assert_eq!(s.checks.len(), 5);
        assert!(s.ffxii.quick, "a map implies quick");
        assert_eq!(s.ffxii.port, 7751);
        assert_eq!(s.checks[3].0, "p");
        assert_eq!(s.checks[0].0, "no_fatal-0");
        assert_eq!(s.checks[1].1, Check::FpsFloor { min: 55.0, window: 5.0, after: 0.0 });
    }
    #[test]
    fn rejects_bad_input() {
        let ck = r#","checks":[{"type":"no_fatal"}]"#;
        assert!(parse(&format!(r#"{{"name":"a","secs":601{ck}}}"#), &none).is_err());
        assert!(parse(&format!(r#"{{"name":"a","secs":0{ck}}}"#), &none).is_err());
        assert!(parse(&format!(r#"{{"name":"a","secs":5,"ffxii":{{"map":"zz"}}{ck}}}"#), &none).is_err());
        assert!(parse(r#"{"name":"a","secs":5,"checks":[{"type":"nope"}]}"#, &none).is_err());
        assert!(parse(r#"{"name":"a","secs":5,"checks":[{"type":"probe","lua":"x"}]}"#, &none).is_err());
        assert!(parse(&format!(r#"{{"name":"a","secs":5,"driver":"command"{ck}}}"#), &none).is_err());
        assert!(parse("{", &none).is_err());
    }
    #[test]
    fn adapter_defaults_fill_paths() {
        let d = |k: &str| if k == "exe" { Some("E.exe".to_string()) } else { None };
        let s = parse(r#"{"name":"a","secs":5,"checks":[{"type":"no_fatal"}]}"#, &d).unwrap();
        assert_eq!(s.ffxii.exe.as_deref(), Some("E.exe"));
    }
}
