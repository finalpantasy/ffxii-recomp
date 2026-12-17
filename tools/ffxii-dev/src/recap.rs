//! `recap <transcript.jsonl>`: a short "what changed, what was checked, what is open" digest
//! of a Claude Code session transcript (plain text from the tool-call record, no model).

use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.get("text").and_then(|t| t.as_str()).map(String::from))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn clip(s: &str, n: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > n {
        format!("{}...", one.chars().take(n).collect::<String>())
    } else {
        one
    }
}

fn is_check(cmd: &str) -> bool {
    const K: &[&str] = &[
        "cargo test", "cargo build", "cargo check", "ctest", "ninja", "cmake --build", "pytest",
        "npm test", "npm run build", "make", "_test", "--mods-list", "verify", "diff", "bars ",
    ];
    K.iter().any(|k| cmd.contains(k))
}

pub fn run(args: &[String]) -> Result<String, String> {
    let path = args.first().ok_or("recap: usage: recap <transcript.jsonl> [--max 12]")?;
    let max: usize = args
        .iter()
        .position(|a| a == "--max")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let (mut first_user, mut last_assistant) = (String::new(), String::new());
    let (mut t0, mut t1) = (String::new(), String::new());
    let mut edits: BTreeMap<String, u32> = BTreeMap::new();
    let mut commits: Vec<String> = Vec::new();
    let mut calls: HashMap<String, (String, String)> = HashMap::new(); // id -> (tool, command)
    let mut checks: Vec<(String, bool, String)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let (mut n_tools, mut n_users) = (0u32, 0u32);
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(ts) = v.get("timestamp").and_then(|t| t.as_str()) {
            if t0.is_empty() {
                t0 = ts.into();
            }
            t1 = ts.into();
        }
        let kind = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let Some(content) = v.pointer("/message/content") else { continue };
        if kind == "user" && content.is_string() {
            n_users += 1;
            if first_user.is_empty() && !text_of(content).starts_with('<') {
                first_user = text_of(content);
            }
        }
        let Some(arr) = content.as_array() else { continue };
        for part in arr {
            match part.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                "text" if kind == "assistant" => {
                    let t = text_of(&Value::String(part["text"].as_str().unwrap_or("").into()));
                    if !t.trim().is_empty() {
                        last_assistant = t;
                    }
                }
                "text" if kind == "user" && first_user.is_empty() && !part["text"].as_str().unwrap_or("").trim_start().starts_with('<') => {
                    first_user = part["text"].as_str().unwrap_or("").into();
                }
                "tool_use" => {
                    n_tools += 1;
                    let name = part["name"].as_str().unwrap_or("").to_string();
                    let input = &part["input"];
                    let id = part["id"].as_str().unwrap_or("").to_string();
                    let mut cmd = String::new();
                    match name.as_str() {
                        "Edit" | "Write" | "NotebookEdit" => {
                            if let Some(p) = input["file_path"].as_str() {
                                *edits.entry(p.replace('\\', "/")).or_default() += 1;
                            }
                        }
                        "Bash" | "PowerShell" => {
                            cmd = input["command"].as_str().unwrap_or("").to_string();
                            if let Some(i) = cmd.find("git commit") {
                                let rest = &cmd[i..];
                                if let Some(m) = rest.find("-m") {
                                    let msg = rest[m + 2..].trim_start().trim_start_matches(['"', '\'']);
                                    let msg = msg.split(['"', '\'']).next().unwrap_or("");
                                    let c = clip(msg.lines().next().unwrap_or(""), 110);
                                    if !commits.contains(&c) {
                                        commits.push(c);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    calls.insert(id, (name, cmd));
                }
                "tool_result" => {
                    let id = part["tool_use_id"].as_str().unwrap_or("");
                    let body = text_of(&part["content"]);
                    let err = part["is_error"].as_bool().unwrap_or(false);
                    if let Some((name, cmd)) = calls.get(id) {
                        if (name == "Bash" || name == "PowerShell") && is_check(cmd) {
                            let low = body.to_lowercase();
                            let bad = err || low.contains("error:") || low.contains("failed") || low.contains("fatal");
                            let tail = body.lines().rev().find(|l| !l.trim().is_empty() && !l.starts_with("Shell cwd")).unwrap_or("");
                            checks.push((clip(cmd, 90), !bad, clip(tail, 90)));
                        } else if err {
                            errors.push(format!("{name}: {}", clip(if cmd.is_empty() { &body } else { cmd }, 90)));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut o = String::new();
    o.push_str(&format!("# Session recap\n\nStarted {t0}, last event {t1}; {n_users} user messages, {n_tools} tool calls.\n"));
    o.push_str(&format!("Task: {}\n\n", clip(&first_user, 300)));
    o.push_str(&format!("## Changed ({} files, {} commits)\n", edits.len(), commits.len()));
    let mut ef: Vec<_> = edits.iter().collect();
    ef.sort_by(|a, b| b.1.cmp(a.1));
    for (p, n) in ef.iter().take(max) {
        o.push_str(&format!("- {p} ({n} edits)\n"));
    }
    if ef.len() > max {
        o.push_str(&format!("- ... {} more\n", ef.len() - max));
    }
    for c in commits.iter().take(max) {
        o.push_str(&format!("- commit: {c}\n"));
    }
    let pass = checks.iter().filter(|c| c.1).count();
    o.push_str(&format!("\n## Checked ({} build/test commands, {} clean, {} with errors)\n", checks.len(), pass, checks.len() - pass));
    for (cmd, ok, tail) in checks.iter().rev().take(max).rev() {
        o.push_str(&format!("- [{}] {cmd} -> {tail}\n", if *ok { "ok" } else { "FAIL" }));
    }
    if !errors.is_empty() {
        o.push_str(&format!("\n## Other tool errors ({})\n", errors.len()));
        for e in errors.iter().rev().take(5).rev() {
            o.push_str(&format!("- {e}\n"));
        }
    }
    o.push_str("\n## Open (last assistant message)\n");
    let open: Vec<&str> = last_assistant
        .lines()
        .filter(|l| {
            let l = l.to_lowercase();
            ["not ", "todo", "open", "unverified", "next", "left", "remain", "gap"].iter().any(|k| l.contains(k))
        })
        .take(8)
        .collect();
    o.push_str(&format!("{}\n", clip(&last_assistant, 500)));
    for l in open {
        o.push_str(&format!("- {}\n", clip(l, 160)));
    }
    Ok(o)
}
