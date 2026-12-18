//! Stand-alone entry for this tool (the combined `gtx` binary links every tool and is slow to rebuild).
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(gtx_evscript::run(&args));
}
