use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
struct Args {
    build: PathBuf,
    main_gen: PathBuf,
    gen_archive: Option<PathBuf>,
    target: String,
    changed: HashSet<String>,
    command: CommandKind,
}

#[derive(Debug)]
enum CommandKind {
    Targets,
    GenRsp(PathBuf),
    Rsp(PathBuf),
    Link {
        output: PathBuf,
        compiler: String,
        lld: bool,
        threads: Option<usize>,
        no_debug: bool,
        no_icf: bool,
    },
}

#[derive(Debug)]
struct LinkEdge {
    inputs: Vec<String>,
    libraries: Vec<String>,
    flags: Vec<String>,
    link_flags: Vec<String>,
    link_path: Vec<String>,
}

fn die(message: impl AsRef<str>) -> ! {
    eprintln!("lanelink: {}", message.as_ref());
    std::process::exit(2)
}

fn value(args: &[String], index: &mut usize) -> String {
    *index += 1;
    args.get(*index)
        .cloned()
        .unwrap_or_else(|| die(format!("{} needs a value", args[*index - 1])))
}

fn parse_args() -> Args {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut build = None;
    let mut main_gen = None;
    let mut gen_archive = None;
    let mut target = "bin/ffxii_recomp.exe".to_string();
    let mut changed = HashSet::new();
    let mut positional = Vec::new();
    let mut index = 0;
    while index < args.len() {
        if positional.first().is_some_and(|arg| arg == "link") {
            positional.push(args[index].clone());
            index += 1;
            continue;
        }
        match args[index].as_str() {
            "--build" => build = Some(PathBuf::from(value(&args, &mut index))),
            "--main-gen" => main_gen = Some(PathBuf::from(value(&args, &mut index))),
            "--gen-archive" => gen_archive = Some(PathBuf::from(value(&args, &mut index))),
            "--target" => target = value(&args, &mut index),
            "--changed" => {
                for name in value(&args, &mut index).split(',') {
                    changed.insert(gen_stem(name));
                }
            }
            "-h" | "--help" => {
                println!("lanelink --build DIR --main-gen DIR [--gen-archive LIB.a] [--target bin/ffxii_recomp.exe] [--changed gen_000,...] targets\n\
                          lanelink --build DIR --main-gen DIR gen-rsp OUT.rsp\n\
                          lanelink --build DIR --main-gen DIR [--gen-archive LIB.a] [--changed gen_000,...] rsp OUT.rsp\n\
                          lanelink --build DIR --main-gen DIR [--gen-archive LIB.a] [--changed gen_000,...] link OUT.exe [--compiler clang++] [--lld] [--threads N] [--no-debug] [--no-icf]\n\
                          Paths in build.ninja are resolved from --build. rsp prints compiler and linker flags.\n\
                          Build LIB.a once with llvm-ar rcsD LIB.a @OUT.rsp. --gen-archive rejects --changed.");
                std::process::exit(0);
            }
            option if option.starts_with('-') => die(format!("unknown option {option}")),
            _ => positional.push(args[index].clone()),
        }
        index += 1;
    }
    let build = build.unwrap_or_else(|| die("--build is required"));
    let main_gen = main_gen.unwrap_or_else(|| die("--main-gen is required"));
    if gen_archive.is_some() && !changed.is_empty() {
        die("--gen-archive cannot be combined with --changed");
    }
    let command = match positional.first().map(String::as_str) {
        Some("targets") if positional.len() == 1 => CommandKind::Targets,
        Some("gen-rsp") if positional.len() == 2 => {
            CommandKind::GenRsp(PathBuf::from(&positional[1]))
        }
        Some("rsp") if positional.len() == 2 => CommandKind::Rsp(PathBuf::from(&positional[1])),
        Some("link") if positional.len() >= 2 => {
            let mut compiler = "clang++".to_string();
            let mut lld = false;
            let mut threads = None;
            let mut no_debug = false;
            let mut no_icf = false;
            let mut index = 2;
            while index < positional.len() {
                match positional[index].as_str() {
                    "--compiler" => compiler = value(&positional, &mut index),
                    "--lld" => lld = true,
                    "--threads" => {
                        threads = Some(
                            value(&positional, &mut index)
                                .parse()
                                .unwrap_or_else(|_| die("--threads needs a positive integer")),
                        );
                    }
                    "--no-debug" => no_debug = true,
                    "--no-icf" => no_icf = true,
                    option => die(format!("unknown link option {option}")),
                }
                index += 1;
            }
            CommandKind::Link {
                output: PathBuf::from(&positional[1]),
                compiler,
                lld,
                threads,
                no_debug,
                no_icf,
            }
        }
        _ => die("expected targets, gen-rsp OUT.rsp, rsp OUT.rsp, or link OUT.exe; use --help"),
    };
    Args {
        build,
        main_gen,
        gen_archive,
        target,
        changed,
        command,
    }
}

fn gen_stem(name: &str) -> String {
    Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(name)
        .split('.')
        .next()
        .unwrap_or(name)
        .to_string()
}

fn unescape(token: &str) -> String {
    let mut output = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(ch) = chars.next() {
        if ch == '$' {
            if let Some(next) = chars.next() {
                output.push(next);
            } else {
                output.push(ch);
            }
        } else {
            output.push(ch);
        }
    }
    output
}

fn tokens(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut token = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '$' => {
                token.push(ch);
                if let Some(next) = chars.next() {
                    token.push(next);
                }
            }
            ' ' | '\t' => {
                if !token.is_empty() {
                    result.push(std::mem::take(&mut token));
                }
            }
            _ => token.push(ch),
        }
    }
    if !token.is_empty() {
        result.push(token);
    }
    result
}

fn split_build_edge(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    for index in 6..bytes.len() {
        if bytes[index] == b':' && (index == 0 || bytes[index - 1] != b'$') {
            return Some((&line[6..index], &line[index + 1..]));
        }
    }
    None
}

fn parse_edge(build: &Path, target: &str) -> Result<LinkEdge, String> {
    let path = build.join("build.ninja");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("read {}: {e}", path.display()))?
        .replace("$\n", " ")
        .replace("$\r\n", " ");
    let lines: Vec<&str> = text.lines().collect();
    let prefix = format!("build {target}");
    let start = lines
        .iter()
        .position(|line| line.starts_with(&prefix))
        .ok_or_else(|| format!("target {target} not found in {}", path.display()))?;
    let (_, rhs) =
        split_build_edge(lines[start]).ok_or_else(|| format!("invalid build edge for {target}"))?;
    let mut parts = tokens(rhs);
    if parts.is_empty() {
        return Err(format!("empty build edge for {target}"));
    }
    parts.remove(0);
    let mut inputs = Vec::new();
    for token in parts {
        if token == "|" || token == "||" {
            break;
        }
        inputs.push(unescape(&token));
    }
    let mut flags = String::new();
    let mut link_flags = String::new();
    let mut libraries = String::new();
    let mut link_path = String::new();
    for line in lines.iter().skip(start + 1) {
        if !line.chars().next().is_some_and(char::is_whitespace) {
            break;
        }
        let line = line.trim();
        if let Some((key, value)) = line.split_once(" = ") {
            match key {
                "FLAGS" => flags = value.to_string(),
                "LINK_FLAGS" => link_flags = value.to_string(),
                "LINK_LIBRARIES" => libraries = value.to_string(),
                "LINK_PATH" => link_path = value.to_string(),
                _ => {}
            }
        }
    }
    Ok(LinkEdge {
        inputs,
        libraries: tokens(&libraries).iter().map(|s| unescape(s)).collect(),
        flags: tokens(&flags).iter().map(|s| unescape(s)).collect(),
        link_flags: tokens(&link_flags).iter().map(|s| unescape(s)).collect(),
        link_path: tokens(&link_path).iter().map(|s| unescape(s)).collect(),
    })
}

fn is_generated(input: &str) -> bool {
    let normalized = input.replace('\\', "/");
    normalized.contains("/generated/full/gen_") && normalized.ends_with(".obj")
}

fn is_local_archive(input: &str) -> bool {
    input.ends_with(".a")
        && !input.starts_with('-')
        && !input.as_bytes().get(1).is_some_and(|b| *b == b':')
        && !input.starts_with('/')
}

fn response(edge: &LinkEdge, args: &Args) -> (Vec<String>, usize, usize) {
    let mut output = Vec::new();
    let mut generated = 0;
    let mut lane = 0;
    for input in &edge.inputs {
        if is_generated(input) && !args.changed.contains(&gen_stem(input)) {
            if generated == 0 {
                if let Some(archive) = &args.gen_archive {
                    output.push("-Wl,--whole-archive".to_string());
                    output.push(archive.to_string_lossy().replace('\\', "/"));
                    output.push("-Wl,--no-whole-archive".to_string());
                }
            }
            if args.gen_archive.is_none() {
                let name = Path::new(input)
                    .file_name()
                    .unwrap_or_else(|| die(format!("invalid generated object path {input}")));
                output.push(
                    args.main_gen
                        .join(name)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
            generated += 1;
        } else {
            output.push(input.clone());
            lane += 1;
        }
    }
    (output, generated, lane)
}

fn link_response_text(objects: &[String], edge: &LinkEdge) -> String {
    let mut text = objects.join("\n");
    text.push('\n');
    for argument in edge.link_path.iter().chain(edge.libraries.iter()) {
        text.push_str(argument);
        text.push('\n');
    }
    text
}

fn validate_rsp(output: &[String], edge: &LinkEdge, build: &Path) {
    for path in output.iter().chain(edge.libraries.iter()) {
        if path.starts_with('-') || path.starts_with("--") || path == "--whole-archive" {
            continue;
        }
        if !path.ends_with(".obj") && !path.ends_with(".a") {
            continue;
        }
        let candidate = Path::new(path);
        let resolved = if candidate.is_absolute() || path.as_bytes().get(1) == Some(&b':') {
            candidate.to_path_buf()
        } else {
            build.join(candidate)
        };
        if !resolved.is_file() {
            die(format!("missing link input {}", resolved.display()));
        }
    }
}

fn main() {
    let args = parse_args();
    let edge = parse_edge(&args.build, &args.target).unwrap_or_else(|e| die(e));
    let (objects, generated, lane) = response(&edge, &args);
    match &args.command {
        CommandKind::Targets => {
            for input in edge.inputs.iter().filter(|input| !is_generated(input)) {
                println!("{input}");
            }
            for library in edge.libraries.iter().filter(|lib| is_local_archive(lib)) {
                println!("{library}");
            }
        }
        CommandKind::GenRsp(path) => {
            if args.gen_archive.is_some() {
                die("gen-rsp does not take --gen-archive");
            }
            validate_rsp(&objects, &edge, &args.build);
            let generated_objects: Vec<&str> = objects
                .iter()
                .map(String::as_str)
                .filter(|path| is_generated(path))
                .collect();
            if generated_objects.is_empty() {
                die("no generated objects found");
            }
            std::fs::write(path, generated_objects.join("\n") + "\n")
                .unwrap_or_else(|e| die(format!("write {}: {e}", path.display())));
            eprintln!("{} generated objects", generated_objects.len());
        }
        CommandKind::Rsp(path) => {
            validate_rsp(&objects, &edge, &args.build);
            let mut text = objects.join("\n");
            text.push('\n');
            text.push_str(&edge.link_path.join(" "));
            if !edge.link_path.is_empty() && !edge.libraries.is_empty() {
                text.push(' ');
            }
            text.push_str(&edge.libraries.join(" "));
            text.push('\n');
            std::fs::write(path, text)
                .unwrap_or_else(|e| die(format!("write {}: {e}", path.display())));
            println!("{} {}", edge.flags.join(" "), edge.link_flags.join(" "));
            eprintln!("{generated} gen objects from the main tree, {lane} from the lane");
        }
        CommandKind::Link {
            output,
            compiler,
            lld,
            threads,
            no_debug,
            no_icf,
        } => {
            validate_rsp(&objects, &edge, &args.build);
            let rsp = args.build.join("lanelink.rsp");
            let text = link_response_text(&objects, &edge);
            std::fs::write(&rsp, text)
                .unwrap_or_else(|e| die(format!("write {}: {e}", rsp.display())));
            if let Some(parent) = output.parent() {
                std::fs::create_dir_all(parent)
                    .unwrap_or_else(|e| die(format!("create {}: {e}", parent.display())));
            }
            let mut command = Command::new(compiler);
            command.current_dir(&args.build).args(&edge.flags);
            let mut index = 0;
            while index < edge.link_flags.len() {
                if *lld
                    && edge.link_flags[index] == "-Xlinker"
                    && edge
                        .link_flags
                        .get(index + 1)
                        .is_some_and(|flag| flag == "--no-as-needed")
                {
                    index += 2;
                    continue;
                }
                command.arg(&edge.link_flags[index]);
                index += 1;
            }
            if *lld {
                command.arg("-fuse-ld=lld");
            }
            if let Some(threads) = threads {
                command.arg(format!("-Wl,--threads={threads}"));
            }
            if *no_debug {
                command.arg("-Wl,--strip-debug");
            }
            if *no_icf {
                command.arg("-Wl,--icf=none");
            }
            command
                .arg(format!("@{}", rsp.display()))
                .arg("-o")
                .arg(output);
            eprintln!("linking {generated} main gen objects and {lane} lane objects");
            let status = command
                .status()
                .unwrap_or_else(|e| die(format!("run {compiler}: {e}")));
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ninja_tokens_preserve_escaped_spaces() {
        assert_eq!(
            tokens("one two$ three A$:/x $$four"),
            ["one", "two$ three", "A$:/x", "$$four"]
        );
        assert_eq!(unescape("two$ three"), "two three");
        assert_eq!(unescape("A$:/x"), "A:/x");
        assert_eq!(unescape("$$four"), "$four");
    }

    #[test]
    fn generated_names_accept_changed_basenames() {
        assert!(is_generated("CMakeFiles/x/generated/full/gen_001.cpp.obj"));
        assert_eq!(gen_stem("gen_001.cpp.obj"), "gen_001");
        assert!(!is_generated("CMakeFiles/x/src/gen_001.cpp.obj"));
    }

    #[test]
    fn local_archives_exclude_absolute_paths() {
        assert!(is_local_archive("swarc/librecomp_x86.a"));
        assert!(!is_local_archive("A:/msys64/lib/libz.a"));
        assert!(!is_local_archive("-lwinmm"));
    }

    #[test]
    fn driver_response_separates_every_argument() {
        let edge = LinkEdge {
            inputs: vec![],
            libraries: vec!["libz.a".into(), "-Xlinker".into(), "--whole-archive".into()],
            flags: vec![],
            link_flags: vec![],
            link_path: vec!["-Llib".into()],
        };
        let text = link_response_text(&["one.obj".into(), "two.obj".into()], &edge);
        assert_eq!(
            text,
            "one.obj\ntwo.obj\n-Llib\nlibz.a\n-Xlinker\n--whole-archive\n"
        );
    }
}
