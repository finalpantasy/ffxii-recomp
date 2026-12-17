//! gtx framegraph: one captured frame into passes, render targets, shader hashes and
//! constant-buffer owners, as JSON and one self-contained HTML page. See the crate README.
mod analyze;
mod html;
mod model;
mod parse;

use gtx_core::{flag, opt, positional, usage, Game, Report};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub use analyze::{analyze, Labels};
pub use model::Capture;

const HELP: &str = "framegraph <capture...> [--frame N] [--out DIR] [--names FILE.tsv] [--game FILE.json]\n  \
    captures: a game log with [passlog]/[cbscan]/rt lines, or a gtx-framegraph/1 .json file\n  \
    --out DIR writes framegraph.html and framegraph.json; --names maps shader hashes (HASH<TAB>name)";

/// Labels from the adapter file: `shader_names`, `target_roles`, `cb_sizes`, plus an optional TSV.
pub fn labels_from(game: &Game, names: Option<&str>) -> Result<Labels, String> {
    let mut l = Labels::default();
    if let Some(o) = game.raw["shader_names"].as_object() {
        for (k, v) in o {
            l.shaders.insert(k.to_ascii_uppercase(), v.as_str().unwrap_or("").to_string());
        }
    }
    if let Some(o) = game.raw["target_roles"].as_object() {
        for (k, v) in o {
            l.target_roles.insert(k.clone(), v.as_str().unwrap_or("").to_string());
        }
    }
    if let Some(o) = game.raw["cb_sizes"].as_object() {
        for (k, v) in o {
            if let Ok(n) = k.parse() {
                l.cb_sizes.insert(n, v.as_str().unwrap_or("").to_string());
            }
        }
    }
    if let Some(p) = names {
        let t = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
        for line in t.lines() {
            if let Some((h, n)) = line.split_once('\t') {
                l.shaders.insert(h.trim().to_ascii_uppercase(), n.trim().to_string());
            }
        }
    }
    Ok(l)
}

/// Reads capture files (text log or JSON) into one capture.
pub fn load(paths: &[String]) -> Result<Capture, String> {
    let mut cap = Capture::default();
    for p in paths {
        let bytes = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
        let text = String::from_utf8_lossy(&bytes);
        if text.trim_start().starts_with('{') {
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("{p}: {e}"))?;
            parse::parse_json(&v, p, &mut cap)?;
        } else {
            parse::parse_text(&text, p, &mut cap);
        }
    }
    Ok(cap)
}

pub fn run(args: &[String]) -> i32 {
    if flag(args, "--help") || flag(args, "-h") {
        println!("gtx {HELP}");
        return gtx_core::PASS;
    }
    let files = positional(args, &["--frame", "--out", "--names", "--game"]);
    if files.is_empty() {
        return usage("framegraph", HELP);
    }
    let game = match Game::load(args) {
        Ok(g) => g,
        Err(e) => return usage("framegraph", &e),
    };
    let labels = match labels_from(&game, opt(args, "--names").as_deref()) {
        Ok(l) => l,
        Err(e) => return usage("framegraph", &e),
    };
    let cap = match load(&files) {
        Ok(c) => c,
        Err(e) => return usage("framegraph", &e),
    };
    if cap.frames.is_empty() {
        return usage("framegraph", "no frames found (no [passlog] frame lines and no JSON frames); see the README for the capture formats");
    }
    let only = match opt(args, "--frame") {
        Some(s) => match s.parse::<usize>() {
            Ok(n) if n < cap.frames.len() => Some(n),
            _ => return usage("framegraph", &format!("--frame {s}: the capture has frames 0..{}", cap.frames.len() - 1)),
        },
        None => None,
    };
    let a = analyze(&cap, &labels, only);
    let mut rep = Report::new("framegraph");
    rep.summary = a.summary.clone();
    for (k, m, d) in &a.findings {
        rep.finding(k, m.clone(), d.clone());
    }
    if let Some(dir) = opt(args, "--out") {
        let d = std::path::Path::new(&dir);
        let w = std::fs::create_dir_all(d)
            .and_then(|_| std::fs::write(d.join("framegraph.json"), serde_json::to_string_pretty(&a.model).unwrap_or_default()))
            .and_then(|_| std::fs::write(d.join("framegraph.html"), html::page(&a.model)));
        if let Err(e) = w {
            return usage("framegraph", &format!("{dir}: {e}"));
        }
        let mut m: BTreeMap<&str, String> = BTreeMap::new();
        m.insert("html", d.join("framegraph.html").display().to_string());
        m.insert("json", d.join("framegraph.json").display().to_string());
        rep.summary["outputs"] = json!(m);
        eprintln!("framegraph: wrote {}", d.join("framegraph.html").display());
    }
    rep.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
PS2 Assembly emulation initiliz[passlog] frame 1: 4 passes, 7 draws
[passlog] f1 p00 rt 1 3072x1024/28 ds 3072x1024/44 draws 0 disp 0 clears 1 vs 0000000000000000 ps 0000000000000000 nps 0
[passlog] f1 p01 rt 1 1024x576/10 ds 1024x576/44 draws 5 disp 0 clears 0 vs 7194FC7C3ADE9D3C ps 00c83ca25031e288 nps 2
[passlog]     vp 0,0 1024x576 n 3 vs 7194FC7C3ADE9D3C ps 00C83CA25031E288
[passlog] f1 p01 cb slot 0 size 928 owner per-object view block
[passlog] f1 p02 rt 1 1024x576/28 ds - draws 1 disp 0 clears 0 vs C3A609410CBEE4BA ps 00BC90356F575896 nps 1
[passlog]     vp 0,0 1024x576 n 3 vs C3A609410CBEE4BA ps 00BC90356F575896
[passlog] f1 p03 rt 1 1024x768/28 ds - draws 1 disp 0 clears 0 vs 0000000000000000 ps 0000000000000000 nps 1
warning: rt 1: 3072x1024 format 28 samples 1, 100.0% not black, mean 1 1 1, min 1 1 1, max 1 1 1, nonfinite 0 -> rt-001.ppm
[cbscan] 300 frames; uploads by size: 16:6938 928:77
[cbscan]   bind 0x4 size 928 off 0x50 view-col0 x151
";

    fn cap() -> Capture {
        let mut c = Capture::default();
        parse::parse_text(LOG, "synthetic", &mut c);
        c
    }

    #[test]
    fn parses_passes_details_and_glued_marker() {
        let c = cap();
        assert_eq!(c.frames.len(), 1);
        let f = &c.frames[0];
        assert_eq!(f.passes.len(), 4);
        assert_eq!(f.claimed_draws, Some(7));
        assert_eq!(f.passes[1].ps, "00C83CA25031E288");
        assert_eq!(f.passes[1].target.fmt, "R16G16B16A16_FLOAT");
        assert_eq!(f.passes[1].details.len(), 1);
        assert_eq!(f.passes[1].cbs[0].owner, "per-object view block");
        assert_eq!(f.passes[0].vs, "");
        assert!(f.passes[2].depth.is_none());
    }

    #[test]
    fn parses_dump_and_cbscan() {
        let c = cap();
        assert_eq!(c.dumps.len(), 1);
        assert_eq!(c.dumps[0].file, "rt-001.ppm");
        assert_eq!(c.cbscan.frames, 300);
        assert_eq!(c.cbscan.uploads, vec![(16, 6938), (928, 77)]);
        assert_eq!(c.cbscan.hits[0].3, "view-col0");
        assert_eq!(c.cbscan.hits[0].4, 151);
    }

    #[test]
    fn analysis_groups_and_finds() {
        let mut l = Labels::default();
        l.shaders.insert("7194FC7C3ADE9D3C".into(), "scene".into());
        l.target_roles.insert("3072x1024".into(), "shadow atlas".into());
        let a = analyze(&cap(), &l, None);
        let f = &a.model["frames"][0];
        assert_eq!(f["passes"][0]["kind"], "shadow atlas");
        assert_eq!(f["passes"][1]["vs"]["name"], "scene");
        assert_eq!(f["stats"]["draws"], 7);
        assert_eq!(f["stats"]["targets"], 4);
        assert_eq!(f["buffers"][0]["size"], 928);
        // pass 3 draws with no hash -> one finding; counts agree -> no mismatch
        assert_eq!(a.findings.len(), 1);
        assert_eq!(a.findings[0].0, "unhashed-draws");
        assert_eq!(a.model["constant_buffer_scan"]["sizes"][1]["size"], 928);
    }

    #[test]
    fn header_mismatch_is_a_finding() {
        let mut c = cap();
        c.frames[0].claimed_passes = Some(9);
        let a = analyze(&c, &Labels::default(), None);
        assert!(a.findings.iter().any(|f| f.0 == "count-mismatch"));
    }

    #[test]
    fn json_capture_and_second_frame_stability() {
        let v: Value = serde_json::from_str(r#"{"frames":[
          {"frame":1,"passes":[{"name":"shadow","targets":[{"w":2048,"h":2048,"format":"Depth32Float"}],"draws":9,"shaders":["aa","bb"],"buffers":[{"slot":0,"size":64,"owner":"camera"}]}]},
          {"frame":2,"passes":[{"name":"shadow","targets":[{"w":2048,"h":2048,"format":"Depth32Float"}],"draws":9,"shaders":["aa","bb"]}]}]}"#).unwrap();
        let mut c = Capture::default();
        parse::parse_json(&v, "j", &mut c).unwrap();
        let a = analyze(&c, &Labels::default(), None);
        assert_eq!(a.model["frames"][0]["passes"][0]["kind"], "shadow");
        assert_eq!(a.model["frames"][0]["passes"][0]["vs"]["hash"], "AA");
        assert_eq!(a.model["frames"][1]["stats"]["same_as_previous"], true);
        assert!(a.findings.is_empty());
    }

    #[test]
    fn html_is_self_contained() {
        let a = analyze(&cap(), &Labels::default(), None);
        let mut m = a.model.clone();
        m["sources"] = json!(["</script><b>x"]);
        let h = html::page(&m);
        assert!(!h.contains("http://") && !h.contains("https://") && !h.contains("src=\""));
        assert!(!h.contains("</script><b>"));
        assert_eq!(h.matches("</script>").count(), 2);
    }

    #[test]
    fn no_frames_is_usage_error() {
        let p = std::env::temp_dir().join("gtx_fg_empty.txt");
        std::fs::write(&p, "nothing here\n").unwrap();
        assert_eq!(run(&[p.display().to_string()]), 2);
    }
}
