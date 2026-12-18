// Modding tools added on top of the core ops (one file each). Every tool registers its operations here, so the
// CLI (`ffxii-mod call`), the MCP server, the JSON API and Mod Studio's command palette all reach them.
//
// A tool module exposes:
//   pub fn catalog() -> Vec<(&'static str, &'static str, Value)>   // name, one-line description, JSON schema
//   pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>>  // None: not this module's op
use crate::ops::Ctx;
use serde_json::Value;

pub mod devport;

macro_rules! tools {
    ($($m:ident),* $(,)?) => {
        $(pub mod $m;)*
        pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
            let mut v = Vec::new();
            $(v.extend($m::catalog());)*
            v
        }
        /// Each tool module with the names of its ops, in registry order (Mod Studio's tools page).
        pub fn groups() -> Vec<(&'static str, Vec<&'static str>)> {
            vec![$((stringify!($m), $m::catalog().into_iter().map(|c| c.0).collect())),*]
        }
        pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
            $(if let Some(r) = $m::call(ctx, op, a) { return Some(r); })*
            None
        }
    };
}

tools!(
    live,         // 1  in-game live editor (dev port)
    boardx,       // 2  license-board editor extras
    mapview,      // 3  map placement viewer
    events,       // 4  event/cutscene timeline
    gambit_build, // 5  gambit condition builder
    formulas,     // 6  formula stages
    textlive,     // 7  text editor with live preview
    textures,     // 8  texture workbench
    models,       // 9  model swap
    sound,        // 10 sound bank editor
    conflicts,    // 11 conflict viewer
    package,      // 12 Nexus packaging
    testrun,      // 13 mod test runner
    saveedit,     // 14 save editor with undo
    drops,        // 15 drop/spawn simulator
    sheets,       // 16 balance spreadsheet (CSV)
    translate,    // 17 translation kit
    helper,       // 18 AI helper over MCP
    profiler,     // 19 per-mod profiler
    rebase,       // 20 mod version updater
);
