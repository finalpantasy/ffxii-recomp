//! Morning page (HTML and markdown) and the "what changed" summary. Output carries stage ids and
//! numbers only, so it holds no story text.
use crate::model::*;

pub fn utc(t: u64) -> String {
    let (days, rem) = ((t / 86400) as i64, t % 86400);
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub struct Summary {
    pub green: usize,
    pub yellow: usize,
    pub red: usize,
    /// First stage (suite order) that is red; if none, the first yellow.
    pub first_bad: Option<(String, Light)>,
    /// (stage, previous light, new light) where the light moved since the previous run.
    pub changes: Vec<(String, Light, Light)>,
    pub build_changed: Option<(String, String)>,
    pub new_stages: Vec<String>,
}

pub fn summarize(run: &Run, prev: Option<&Run>) -> Summary {
    let (mut g, mut y, mut r) = (0, 0, 0);
    let mut first_red = None;
    let mut first_yellow = None;
    let mut changes = Vec::new();
    let mut new_stages = Vec::new();
    for s in &run.stages {
        let Some(v) = run.verdicts.get(&s.id) else { continue };
        match v.light {
            Light::Green => g += 1,
            Light::Yellow => {
                y += 1;
                first_yellow.get_or_insert((s.id.clone(), Light::Yellow));
            }
            Light::Red => {
                r += 1;
                first_red.get_or_insert((s.id.clone(), Light::Red));
            }
        }
        if let Some(p) = prev {
            match p.verdicts.get(&s.id) {
                Some(pv) if pv.light != v.light => changes.push((s.id.clone(), pv.light, v.light)),
                None => new_stages.push(s.id.clone()),
                _ => {}
            }
        }
    }
    let build_changed = prev.filter(|p| p.build != run.build).map(|p| (p.build.clone(), run.build.clone()));
    Summary { green: g, yellow: y, red: r, first_bad: first_red.or(first_yellow), changes, build_changed, new_stages }
}

fn f1(v: Option<f64>) -> String {
    v.map_or("-".into(), |x| format!("{x:.1}"))
}

fn noisy_of(s: &StageResult) -> String {
    format!("{}/{}", s.samples().iter().filter(|r| r.noisy).count(), s.samples().len())
}

pub fn markdown(run: &Run, prev: Option<&Run>) -> String {
    let s = summarize(run, prev);
    let mut o = format!("# Regression farm: {} ({})\n\nBuild `{}`, started {}. {} red, {} yellow, {} green of {} stages.\n\n", run.suite, run.id, run.build, utc(run.started), s.red, s.yellow, s.green, run.stages.len());
    match &s.first_bad {
        Some((id, l)) => o += &format!("**First {} stage: `{id}`**: {}\n\n", l.name(), run.verdicts[id].reasons.join("; ")),
        None => o += "**All stages green.**\n\n",
    }
    o += "## Since the last run\n\n";
    match prev {
        None => o += "No earlier run.\n\n",
        Some(p) => {
            o += &format!("Compared with `{}` ({}).\n\n", p.id, utc(p.started));
            if let Some((a, b)) = &s.build_changed {
                o += &format!("- Build changed: `{a}` -> `{b}`\n");
            }
            for (id, a, b) in &s.changes {
                o += &format!("- `{id}`: {} -> {}\n", a.name(), b.name());
            }
            for id in &s.new_stages {
                o += &format!("- `{id}`: new stage\n");
            }
            if s.changes.is_empty() && s.new_stages.is_empty() && s.build_changed.is_none() {
                o += "- Nothing changed.\n";
            }
            o += "\n";
        }
    }
    o += "## Stages\n\n| Stage | Light | Game CPU ms/frame | Fps mean | Fps min | Field at (s) | Noisy runs | Fatals | Notes |\n|---|---|---|---|---|---|---|---|---|\n";
    for st in &run.stages {
        let v = &run.verdicts[&st.id];
        o += &format!("| {} | {} | {} | {} | {} | {} | {} | {} | {} |\n", st.id, v.light.name(), f1(st.cpu_ms), f1(st.fps_mean), f1(st.fps_min), f1(st.field_at), noisy_of(st), st.fatals, v.reasons.join("; "));
    }
    o
}

pub fn html(run: &Run, prev: Option<&Run>) -> String {
    let s = summarize(run, prev);
    let mut o = String::from("<!doctype html><meta charset=utf-8><title>Regression farm</title><style>body{font:14px system-ui;margin:24px;background:#12141a;color:#e6e8ee}h1{margin:0 0 4px}table{border-collapse:collapse;width:100%;margin-top:12px}td,th{padding:5px 9px;border-bottom:1px solid #2a2e3a;text-align:left}th{color:#9aa3b8}.green{background:#1f6f43}.yellow{background:#9a7b12}.red{background:#a23030}.pill{padding:2px 9px;border-radius:9px;color:#fff}.box{background:#1b1e27;padding:10px 14px;border-radius:8px;margin:12px 0}small{color:#9aa3b8}</style>");
    o += &format!("<h1>Regression farm: {}</h1><small>run {} · build {} · {}</small>", esc(&run.suite), esc(&run.id), esc(&run.build), utc(run.started));
    o += &format!("<div class=box><span class='pill red'>{} red</span> <span class='pill yellow'>{} yellow</span> <span class='pill green'>{} green</span> of {} stages", s.red, s.yellow, s.green, run.stages.len());
    match &s.first_bad {
        Some((id, l)) => o += &format!("<p><b>First {} stage: {}</b>: {}</p>", l.name(), esc(id), esc(&run.verdicts[id].reasons.join("; "))),
        None => o += "<p><b>All stages green.</b></p>",
    }
    o += "</div><h2>Since the last run</h2><div class=box>";
    match prev {
        None => o += "No earlier run.",
        Some(p) => {
            o += &format!("<small>compared with {} ({})</small><ul>", esc(&p.id), utc(p.started));
            if let Some((a, b)) = &s.build_changed {
                o += &format!("<li>Build changed: {} → {}</li>", esc(a), esc(b));
            }
            for (id, a, b) in &s.changes {
                o += &format!("<li>{}: <span class='pill {}'>{}</span> → <span class='pill {}'>{}</span></li>", esc(id), a.name(), a.name(), b.name(), b.name());
            }
            for id in &s.new_stages {
                o += &format!("<li>{}: new stage</li>", esc(id));
            }
            if s.changes.is_empty() && s.new_stages.is_empty() && s.build_changed.is_none() {
                o += "<li>Nothing changed.</li>";
            }
            o += "</ul>";
        }
    }
    o += "</div><h2>Stages</h2><table><tr><th>Stage<th>Light<th>Game CPU ms/frame<th>Fps mean<th>Fps min<th>Field at (s)<th>Noisy runs<th>Fatals<th>Notes</tr>";
    for st in &run.stages {
        let v = &run.verdicts[&st.id];
        o += &format!("<tr><td>{}<td><span class='pill {}'>{}</span><td>{}<td>{}<td>{}<td>{}<td>{}<td>{}<td>{}</tr>", esc(&st.id), v.light.name(), v.light.name(), f1(st.cpu_ms), f1(st.fps_mean), f1(st.fps_min), f1(st.field_at), noisy_of(st), st.fatals, esc(&v.reasons.join("; ")));
    }
    o += "</table>";
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(id: &str, build: &str, lights: &[(&str, Light)]) -> Run {
        let mut r = Run { id: id.into(), suite: "s".into(), build: build.into(), started: 1_800_000_000, ..Default::default() };
        for (i, l) in lights {
            r.stages.push(StageResult { id: i.to_string(), status: "pass".into(), ..Default::default() });
            r.verdicts.insert(i.to_string(), Verdict { light: *l, reasons: vec![format!("why <{i}>")] });
        }
        r
    }
    #[test]
    fn utc_known_date() {
        assert_eq!(utc(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc(1_800_000_000), "2027-01-15 08:00 UTC");
    }
    #[test]
    fn first_bad_prefers_red_and_changes_listed() {
        let prev = run("r1", "b1", &[("a", Light::Green), ("b", Light::Green), ("c", Light::Red)]);
        let cur = run("r2", "b2", &[("a", Light::Yellow), ("b", Light::Green), ("c", Light::Red), ("d", Light::Red)]);
        let s = summarize(&cur, Some(&prev));
        assert_eq!(s.first_bad, Some(("c".into(), Light::Red)));
        assert_eq!(s.changes, vec![("a".into(), Light::Green, Light::Yellow)]);
        assert_eq!(s.new_stages, vec!["d".to_string()]);
        assert_eq!(s.build_changed, Some(("b1".into(), "b2".into())));
        assert_eq!((s.red, s.yellow, s.green), (2, 1, 1));
    }
    #[test]
    fn pages_render_and_escape() {
        let cur = run("r2", "b2", &[("a", Light::Red)]);
        let h = html(&cur, None);
        assert!(h.contains("why &lt;a&gt;") && h.contains("First red stage: a"));
        let m = markdown(&cur, None);
        assert!(m.contains("No earlier run.") && m.contains("| a | red |"));
        let ok = run("r3", "b", &[("a", Light::Green)]);
        assert!(markdown(&ok, Some(&ok)).contains("Nothing changed."));
        assert!(markdown(&ok, None).contains("All stages green."));
    }
}
