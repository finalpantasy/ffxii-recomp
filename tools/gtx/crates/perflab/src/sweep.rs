//! Sweep spec (what to measure) and the adapter's way of turning a setting into launch arguments.
//!
//! ```json
//! {"name":"ffxii-golmore","driver":"ffxii-dev",
//!  "scenario":{"preset":"party","secs":20,"settle":15},
//!  "baseline":{"fps":240,"res":"1280x720","render_scale":1.0},
//!  "axes":[{"name":"render_scale","values":[0.5,1.0,2.0]},{"name":"fps","values":[60,120,165,240],"pin":true}]}
//! ```
//! Values of an axis run from the lowest quality to the highest. `pin` axes are set by the machine class,
//! not chosen by the recommendation. The adapter file's `perflab.settings` says how each setting reaches the
//! game: `{"arg":"--res"}`, `{"env":"FFXII_RENDER_SCALE"}`, `{"ini":"Shadow"}` (any mix).
use crate::budget::same;
use serde_json::{json, Value};

pub fn show(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        o => o.to_string(),
    }
}

/// One planned run: id, full settings.
pub fn plan(spec: &Value) -> Result<(Value, Vec<(String, Value)>), String> {
    let baseline = spec["baseline"].clone();
    if !baseline.is_object() {
        return Err("sweep: 'baseline' must be an object of settings".into());
    }
    let mut runs = vec![("base".to_string(), baseline.clone())];
    for ax in spec["axes"].as_array().ok_or("sweep: 'axes' must be a list")? {
        let name = ax["name"].as_str().ok_or("sweep: axis without a name")?;
        for v in ax["values"].as_array().ok_or(format!("sweep: axis {name} has no 'values'"))? {
            if baseline.get(name).map_or(false, |b| same(b, v)) {
                continue;
            }
            let mut s = baseline.clone();
            s[name] = v.clone();
            runs.push((format!("{name}={}", show(v)), s));
        }
    }
    Ok((baseline, runs))
}

#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub ini: Vec<(String, String)>,
}

pub fn apply(settings: &Value, map: &Value) -> Result<Applied, String> {
    let mut a = Applied::default();
    for (k, v) in settings.as_object().ok_or("settings must be an object")? {
        let m = map.get(k).ok_or(format!("the adapter's perflab.settings has no entry for '{k}'"))?;
        let val = show(v);
        if let Some(f) = m["arg"].as_str() {
            a.args.push(f.to_string());
            a.args.push(val.clone());
        }
        if let Some(e) = m["env"].as_str() {
            a.env.push((e.to_string(), val.clone()));
        }
        if let Some(i) = m["ini"].as_str() {
            a.ini.push((i.to_string(), val.clone()));
        }
        if m["arg"].is_null() && m["env"].is_null() && m["ini"].is_null() {
            return Err(format!("perflab.settings.{k} needs arg, env or ini"));
        }
    }
    Ok(a)
}

pub fn demo_map() -> Value {
    json!({"fps": {"arg": "--fps", "env": "FFXII_FPS"}, "res": {"arg": "--res"}, "render_scale": {"env": "FFXII_RENDER_SCALE"}, "shadows": {"ini": "Shadow"}})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_skips_the_baseline_value() {
        let spec = json!({"baseline": {"fps": 240, "render_scale": 1.0}, "axes": [{"name": "render_scale", "values": [0.5, 1.0, 2.0]}, {"name": "fps", "values": [60, 240]}]});
        let (_, runs) = plan(&spec).unwrap();
        let ids: Vec<&str> = runs.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(ids, ["base", "render_scale=0.5", "render_scale=2.0", "fps=60"]);
        assert_eq!(runs[1].1["fps"], 240);
    }
    #[test]
    fn plan_needs_baseline_and_axes() {
        assert!(plan(&json!({"axes": []})).is_err());
        assert!(plan(&json!({"baseline": {}})).is_err());
    }
    #[test]
    fn apply_maps_each_kind() {
        let a = apply(&json!({"fps": 120, "res": "1920x1080", "shadows": "High"}), &demo_map()).unwrap();
        assert_eq!(a.args, ["--fps", "120", "--res", "1920x1080"]);
        assert_eq!(a.env, [("FFXII_FPS".to_string(), "120".to_string())]);
        assert_eq!(a.ini, [("Shadow".to_string(), "High".to_string())]);
    }
    #[test]
    fn unknown_setting_is_an_error() {
        assert!(apply(&json!({"bloom": 1}), &demo_map()).unwrap_err().contains("bloom"));
        assert!(apply(&json!({"x": 1}), &json!({"x": {}})).is_err());
    }
}
