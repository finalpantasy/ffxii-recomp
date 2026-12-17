//! Stage 4: control-flow graph per function, written as one self-contained HTML page (inline SVG,
//! no scripts that load anything, no network).
use crate::ebp::{self, Ebp, Entry};
use crate::ops::{Flow, OpTable};
use crate::sym::{walk, Arity, Walk};
use gtx_core::{opt, positional, usage};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Fall,
    Jump,
    Taken,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub start: usize,
    pub end: usize,
    pub first: usize,
    pub count: usize,
    pub lines: Vec<String>,
    pub exit: &'static str,
}

#[derive(Debug, Clone)]
pub struct Graph {
    pub name: String,
    pub start: usize,
    pub blocks: Vec<Block>,
    pub edges: Vec<(usize, usize, EdgeKind)>,
    /// Jump targets that leave the function: (from block, target offset).
    pub external: Vec<(usize, usize)>,
}

pub fn function_graphs(d: &[u8], tab: &OpTable, e: &Ebp, en: &Entry, w: &Walk) -> Vec<Graph> {
    let mut starts: Vec<(usize, String)> = en.funcs.iter().map(|f| (f.start, f.name.clone())).collect();
    starts.sort();
    starts.dedup_by_key(|s| s.0);
    let _ = (d, e);
    let mut out = Vec::new();
    for (k, (s, name)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map(|x| x.0).unwrap_or(en.end);
        let mut ins: Vec<&ebp::Ins> = w.ins.iter().filter(|i| i.off >= *s && i.off < end).collect();
        // trailing NOP padding after the last RET/JMP is alignment, not code
        if let Some(k) = ins.iter().rposition(|i| i.op != 0) {
            if matches!(tab.get(ins[k].op).map(|d| d.flow), Some(Flow::Ret | Flow::Jump | Flow::Halt)) {
                ins.truncate(k + 1);
            }
        }
        if ins.is_empty() {
            continue;
        }
        let mut leaders: BTreeSet<usize> = BTreeSet::new();
        leaders.insert(*s);
        for (j, i) in ins.iter().enumerate() {
            let def = tab.get(i.op).unwrap();
            if let Some(t) = ebp::target(tab, en, i) {
                if t >= *s && t < end {
                    leaders.insert(t);
                }
                if let Some(n) = ins.get(j + 1) {
                    leaders.insert(n.off);
                }
            }
            if matches!(def.flow, Flow::Ret | Flow::Halt | Flow::Jump) {
                if let Some(n) = ins.get(j + 1) {
                    leaders.insert(n.off);
                }
            }
        }
        let lead: Vec<usize> = leaders.into_iter().filter(|o| ins.iter().any(|i| i.off == *o)).collect();
        let idx_of: BTreeMap<usize, usize> = lead.iter().enumerate().map(|(b, o)| (*o, b)).collect();
        let mut blocks = Vec::new();
        let mut edges = Vec::new();
        let mut external = Vec::new();
        for (b, &bs) in lead.iter().enumerate() {
            let be = lead.get(b + 1).copied().unwrap_or(end);
            let bi: Vec<&&ebp::Ins> = ins.iter().filter(|i| i.off >= bs && i.off < be).collect();
            let last = bi.last().unwrap();
            let def = tab.get(last.op).unwrap();
            let mut lines = Vec::new();
            for i in &bi {
                if let Some(n) = w.notes.get(&i.off) {
                    let name = &tab.get(i.op).unwrap().name;
                    let l = if name.starts_with("CALL") { format!("{} {:#x} {}", name.to_lowercase(), i.arg.unwrap_or(0), n) } else { n.clone() };
                    lines.push(if l.chars().count() > 52 { format!("{}…", l.chars().take(51).collect::<String>()) } else { l });
                }
            }
            if lines.len() > 6 {
                let more = lines.len() - 5;
                lines.truncate(5);
                lines.push(format!("(+{more} more)"));
            }
            let tgt = ebp::target(tab, en, last);
            let exit = match def.flow {
                Flow::Ret => "ret",
                Flow::Halt => "halt",
                Flow::Jump => "jump",
                Flow::Cond => "cond",
                Flow::Next => "fall",
            };
            let edge = |t: usize, kind: EdgeKind, edges: &mut Vec<_>, external: &mut Vec<_>| match idx_of.get(&t) {
                Some(&tb) => edges.push((b, tb, kind)),
                None => external.push((b, t)),
            };
            match def.flow {
                Flow::Ret | Flow::Halt => {}
                Flow::Jump => {
                    if let Some(t) = tgt {
                        edge(t, EdgeKind::Jump, &mut edges, &mut external);
                    }
                }
                Flow::Cond => {
                    if let Some(t) = tgt {
                        edge(t, EdgeKind::Taken, &mut edges, &mut external);
                    }
                    if be < end {
                        edge(be, EdgeKind::Fall, &mut edges, &mut external);
                    }
                }
                Flow::Next => {
                    if be < end {
                        edge(be, EdgeKind::Fall, &mut edges, &mut external);
                    }
                }
            }
            blocks.push(Block { start: bs, end: be, first: bi[0].op as usize, count: bi.len(), lines, exit });
        }
        out.push(Graph { name: name.clone(), start: *s, blocks, edges, external });
    }
    out
}

/// Layer = longest path from the entry block over forward edges; back edges (to an ancestor) are drawn dashed.
pub fn layout(g: &Graph) -> (Vec<(f64, f64)>, Vec<bool>, f64, f64) {
    const BW: f64 = 300.0;
    const GX: f64 = 40.0;
    const GY: f64 = 56.0;
    let n = g.blocks.len();
    let mut adj = vec![Vec::new(); n];
    for (i, &(a, b, _)) in g.edges.iter().enumerate() {
        adj[a].push((b, i));
    }
    // DFS for back edges.
    let mut state = vec![0u8; n];
    let mut back = vec![false; g.edges.len()];
    let mut stack = vec![(0usize, 0usize)];
    if n > 0 {
        state[0] = 1;
    }
    while let Some(&mut (v, ref mut k)) = stack.last_mut() {
        if *k < adj[v].len() {
            let (w, ei) = adj[v][*k];
            *k += 1;
            match state[w] {
                0 => {
                    state[w] = 1;
                    stack.push((w, 0));
                }
                1 => back[ei] = true,
                _ => {}
            }
        } else {
            state[v] = 2;
            stack.pop();
        }
    }
    let mut layer = vec![0usize; n];
    let mut changed = true;
    let mut guard = 0;
    while changed && guard < n + 2 {
        changed = false;
        guard += 1;
        for (i, &(a, b, _)) in g.edges.iter().enumerate() {
            if !back[i] && layer[b] < layer[a] + 1 {
                layer[b] = layer[a] + 1;
                changed = true;
            }
        }
    }
    let nl = layer.iter().copied().max().unwrap_or(0) + 1;
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); nl];
    for b in 0..n {
        rows[layer[b]].push(b);
    }
    let mut xs = vec![0.0f64; n];
    let mut order: Vec<f64> = (0..n).map(|b| b as f64).collect();
    for _ in 0..2 {
        for r in 0..nl {
            // barycenter of already placed predecessors
            let mut keyed: Vec<(f64, usize)> = rows[r]
                .iter()
                .map(|&b| {
                    let preds: Vec<f64> = g.edges.iter().enumerate().filter(|(i, e)| e.1 == b && !back[*i]).map(|(_, e)| order[e.0]).collect();
                    (if preds.is_empty() { order[b] } else { preds.iter().sum::<f64>() / preds.len() as f64 }, b)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
            for (pos, (_, b)) in keyed.iter().enumerate() {
                order[*b] = pos as f64 + r as f64 * 1e-3;
                rows[r][pos] = *b;
            }
        }
    }
    let widest = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let total_w = widest as f64 * (BW + GX) + GX;
    let mut pos = vec![(0.0, 0.0); n];
    let mut y = 20.0;
    let mut ys = vec![0.0; nl];
    for r in 0..nl {
        let h = rows[r].iter().map(|&b| block_h(&g.blocks[b])).fold(0.0f64, f64::max);
        ys[r] = y;
        y += h + GY;
        let rw = rows[r].len() as f64 * (BW + GX) - GX;
        let x0 = (total_w - rw) / 2.0;
        for (k, &b) in rows[r].iter().enumerate() {
            xs[b] = x0 + k as f64 * (BW + GX);
            pos[b] = (xs[b], ys[r]);
        }
    }
    (pos, back, total_w, y + 20.0)
}

pub fn block_h(b: &Block) -> f64 {
    18.0 + 15.0 * (1 + b.lines.len()) as f64
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn svg(g: &Graph) -> String {
    let (pos, back, w, h) = layout(g);
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"0 0 {w:.0} {h:.0}\" font-family=\"Consolas,monospace\" font-size=\"11\">\n");
    s += "<defs><marker id=\"a\" markerWidth=\"8\" markerHeight=\"8\" refX=\"7\" refY=\"4\" orient=\"auto\"><path d=\"M0,0 L8,4 L0,8 z\" fill=\"context-stroke\"/></marker></defs>\n";
    for (i, &(a, b, k)) in g.edges.iter().enumerate() {
        let (ax, ay) = (pos[a].0 + 150.0, pos[a].1 + block_h(&g.blocks[a]));
        let (bx, by) = (pos[b].0 + 150.0, pos[b].1);
        let col = match k {
            EdgeKind::Taken => "#2e8b57",
            EdgeKind::Fall => "#8a8f98",
            EdgeKind::Jump => "#3b6fd4",
        };
        if back[i] {
            let (ax, ay) = (pos[a].0 + 300.0, pos[a].1 + block_h(&g.blocks[a]) / 2.0);
            let (bx, by) = (pos[b].0 + 300.0, pos[b].1 + 10.0);
            s += &format!("<path d=\"M{ax:.0},{ay:.0} C{:.0},{ay:.0} {:.0},{by:.0} {bx:.0},{by:.0}\" fill=\"none\" stroke=\"#c0392b\" stroke-dasharray=\"4 3\" marker-end=\"url(#a)\"/>\n", ax + 60.0, bx + 60.0);
        } else {
            let my = (ay + by) / 2.0;
            s += &format!("<path d=\"M{ax:.0},{ay:.0} C{ax:.0},{my:.0} {bx:.0},{my:.0} {bx:.0},{by:.0}\" fill=\"none\" stroke=\"{col}\" marker-end=\"url(#a)\"/>\n");
        }
    }
    for (b, blk) in g.blocks.iter().enumerate() {
        let (x, y) = pos[b];
        let hh = block_h(blk);
        let fill = match blk.exit {
            "ret" | "halt" => "#fdecea",
            "cond" => "#eaf4ec",
            _ => "#f4f6fa",
        };
        s += &format!("<g><rect x=\"{x:.0}\" y=\"{y:.0}\" width=\"300\" height=\"{hh:.0}\" rx=\"4\" fill=\"{fill}\" stroke=\"#555\"/>");
        s += &format!("<text x=\"{:.0}\" y=\"{:.0}\" font-weight=\"bold\">{:#x}..{:#x}  {} ins  [{}]</text>", x + 6.0, y + 14.0, blk.start, blk.end, blk.count, blk.exit);
        for (k, l) in blk.lines.iter().enumerate() {
            s += &format!("<text x=\"{:.0}\" y=\"{:.0}\">{}</text>", x + 6.0, y + 29.0 + 15.0 * k as f64, esc(l));
        }
        s += "</g>\n";
    }
    for (i, &(b, t)) in g.external.iter().enumerate() {
        let (x, y) = pos[b];
        s += &format!("<text x=\"{:.0}\" y=\"{:.0}\" fill=\"#c0392b\">→ outside function @{t:#x}</text>", x + 6.0, y + block_h(&g.blocks[b]) + 12.0 + 0.0 * i as f64);
    }
    s += "</svg>";
    s
}

pub fn page(title: &str, d: &[u8], tab: &OpTable, e: &Ebp, arity: &Arity, only_entry: Option<usize>) -> String {
    let mut body = String::new();
    let mut nfun = 0;
    let mut nblocks = 0;
    for en in &e.entries {
        if only_entry.map(|x| x != en.idx).unwrap_or(false) {
            continue;
        }
        let w = walk(d, tab, e, en, arity);
        body += &format!("<h2>Entry {} <small>id {:#x}, flags {:#x}, code {:#x}..{:#x}</small></h2>\n", en.idx, en.raw[0], en.raw[1], en.code, en.end);
        for g in function_graphs(d, tab, e, en, &w) {
            nfun += 1;
            nblocks += g.blocks.len();
            body += &format!("<details{}><summary>fn <b>{}</b> @{:#x} — {} blocks, {} edges</summary><div class=\"sc\">{}</div></details>\n", if g.blocks.len() <= 40 { " open" } else { "" }, esc(&g.name), g.start, g.blocks.len(), g.edges.len(), svg(&g));
        }
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{t}</title><style>body{{font:14px system-ui,sans-serif;margin:16px;background:#fff;color:#222}}h2 small{{font-weight:normal;color:#666;font-size:12px}}details{{margin:8px 0;border:1px solid #ccd;border-radius:6px;padding:4px 8px}}summary{{cursor:pointer}}.sc{{overflow:auto;max-height:80vh}}.k span{{margin-right:14px}}</style></head><body><h1>{t}</h1><p class=\"k\"><span style=\"color:#2e8b57\">━ branch taken</span><span style=\"color:#8a8f98\">━ falls through</span><span style=\"color:#3b6fd4\">━ jump</span><span style=\"color:#c0392b\">╌ back edge (loop)</span> &nbsp; {nfun} functions, {nblocks} blocks. Generated by gtx evscript cfg; no external resources.</p>{body}</body></html>",
        t = esc(title),
        body = body
    )
}

pub fn cmd(args: &[String]) -> i32 {
    let tab = match crate::load_table(args) {
        Ok(t) => t,
        Err(e) => return usage("evscript", &e),
    };
    let arity = match crate::flags::load_arity(args) {
        Ok(a) => a,
        Err(e) => return usage("evscript", &e),
    };
    let pos = positional(args, &["--exe", "--ops", "--out", "--game", "--entry", "--text-calls", "--arity"]);
    let (Some(path), Some(out)) = (pos.first(), opt(args, "--out")) else {
        return usage("evscript", "cfg FILE.ebp --out FILE.html [--entry N]");
    };
    let d = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => return usage("evscript", &format!("{path}: {e}")),
    };
    let e = match ebp::parse(&d) {
        Ok(e) => e,
        Err(m) => return usage("evscript", &format!("{path}: {m}")),
    };
    let title = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let html = page(&format!("Control flow: {title}"), &d, &tab, &e, &arity, opt(args, "--entry").and_then(|s| s.parse().ok()));
    if let Some(p) = std::path::Path::new(&out).parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Err(er) = std::fs::write(&out, html) {
        return usage("evscript", &format!("{out}: {er}"));
    }
    println!("{}", serde_json::json!({"tool": "evscript-cfg", "ok": true, "out": out, "entries": e.entries.len()}));
    gtx_core::PASS
}
