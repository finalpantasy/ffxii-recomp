//! `gtx`: one executable for the reusable game tools. `gtx <tool> [args]`.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = if args.is_empty() { &args[..] } else { &args[1..] };
    let code = match args.first().map(|s| s.as_str()) {
        Some("hooks-audit") => gtx_hooks_audit::run(rest),
        Some("perfdiff") => gtx_perfdiff::run(rest),
        Some("savediff") => gtx_savediff::run(rest),
        Some("modlint") => gtx_modlint::run(rest),
        Some("scenario") => gtx_scenario::run(rest),
        Some("lifter-diff") => gtx_lifter_diff::run(rest),
        Some("oracle-fuzz") => gtx_oracle_fuzz::run(rest),
        Some("symbols") => gtx_symbols::run(rest),
        Some("importwatch") => gtx_importwatch::run(rest),
        Some("framegraph") => gtx_framegraph::run(rest),
        Some("farm") => gtx_farm::run(rest),
        Some("inspector") => gtx_inspector::run(rest),
        Some("assetlab") => gtx_assetlab::run(rest),
        Some("perflab") => gtx_perflab::run(rest),
        Some("evscript") => gtx_evscript::run(rest),
        Some("doctor") => gtx_doctor::run(rest),
        Some("parity") => gtx_parity::run(rest),
        Some("new-recomp") => gtx_recompkit::run(rest),
        _ => {
            eprintln!("usage: gtx <hooks-audit|perfdiff|savediff|modlint|scenario|lifter-diff|oracle-fuzz|symbols|importwatch|framegraph|farm|inspector|assetlab|perflab|evscript|doctor|parity|new-recomp> [args]\nevery tool prints JSON on stdout; exit 0 pass, 1 findings, 2 bad usage; --game FILE.json picks the game adapter");
            gtx_core::USAGE
        }
    };
    std::process::exit(code);
}
