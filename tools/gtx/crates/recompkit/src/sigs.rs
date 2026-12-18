//! Middleware, graphics/audio API and anti-tamper fingerprints: import DLL names plus ASCII strings
//! (case-insensitive) in the file. These are indicators for a human to read, not proof.
use crate::pe::{Pe, Section};
use serde_json::{json, Value};

/// name, category, strong needles (one is enough), weak needles (two are needed).
pub const MIDDLEWARE: &[(&str, &str, &[&str], &[&str])] = &[
    ("PhyreEngine", "engine", &["phyreengine"], &["phyre"]),
    ("Unity player", "engine", &["unityplayer", "unity technologies"], &["unity default resources"]),
    ("Mono runtime", "scripting", &["mono_jit_init", "mono-2.0-bdwgc", "mono-2.0"], &["mono_"]),
    ("IL2CPP", "scripting", &["il2cpp_init", "gameassembly.dll"], &["il2cpp"]),
    ("Unreal Engine", "engine", &["unrealengine", "unreal engine", "/script/engine"], &[]),
    ("Godot", "engine", &["godot engine"], &[]),
    ("Lua", "scripting", &["lua_pushcclosure", "lual_newstate", "lua_newstate", "$lua:", "lua 5."], &["lual_", "lua_"]),
    ("LuaJIT", "scripting", &["luajit"], &[]),
    ("zlib", "compression", &[" inflate 1.", " deflate 1."], &["incorrect header check", "incorrect data check", "invalid distance too far back"]),
    ("CRIWARE", "audio-video", &["cri middleware", "criware", "criatom", "cri_atom"], &["hca", "cri_"]),
    ("Ogg Vorbis", "audio", &["vorbis_info_init", "vorbis_synthesis", "xiph.org libvorbis"], &["oggs", "vorbis"]),
    ("libvpx / WebM", "video", &["libvpx", "vpx_codec_", "libwebm"], &["webm"]),
    ("FMOD", "audio", &["fmod_system_create", "fmod studio", "fmod ex"], &[]),
    ("Wwise", "audio", &["aksoundengine", "ak::soundengine", "wwise"], &[]),
    ("Bink Video", "video", &["bink video", "binkopen", "binkw64", "binkw32"], &[]),
    ("Havok", "physics", &["hkpworld", "havok"], &[]),
    ("PhysX", "physics", &["physx", "pxfoundation"], &[]),
    ("Bullet", "physics", &["btdiscretedynamicsworld"], &[]),
    ("Scaleform", "ui", &["scaleform"], &[]),
    ("CEF", "ui", &["libcef"], &[]),
    ("OpenSSL", "crypto", &["openssl "], &["ssl_ctx_new"]),
    ("libcurl", "network", &["libcurl/"], &["curl_easy_"]),
    ("SQLite", "storage", &["sqlite format 3", "sqlite3_open"], &[]),
    ("Steamworks", "platform", &["steam_api", "steamapi_init"], &[]),
    ("Epic Online Services", "platform", &["eossdk"], &[]),
];

/// (name, DLL name stems that count as import evidence, string needles).
pub const APIS: &[(&str, &str, &[&str], &[&str])] = &[
    ("Direct3D 9", "graphics", &["d3d9"], &["direct3dcreate9"]),
    ("Direct3D 10", "graphics", &["d3d10", "d3d10_1", "d3d10core"], &["d3d10createdevice"]),
    ("Direct3D 11", "graphics", &["d3d11"], &["d3d11createdevice"]),
    ("Direct3D 12", "graphics", &["d3d12"], &["d3d12createdevice"]),
    ("DXGI", "graphics", &["dxgi"], &["createdxgifactory"]),
    ("D3DCompiler", "graphics", &["d3dcompiler_43", "d3dcompiler_47", "d3dcompiler_46", "d3dcompiler_44", "d3dcompiler_45", "d3dcompiler_42"], &["d3dcompile"]),
    ("OpenGL", "graphics", &["opengl32"], &["wglcreatecontext"]),
    ("Vulkan", "graphics", &["vulkan-1"], &["vkcreateinstance"]),
    ("XAudio2", "audio", &["xaudio2_7", "xaudio2_8", "xaudio2_9", "xaudio2_9redist"], &["xaudio2create"]),
    ("DirectSound", "audio", &["dsound"], &["directsoundcreate"]),
    ("WASAPI", "audio", &["mmdevapi"], &["immdeviceenumerator", "audioclient"]),
    ("OpenAL", "audio", &["openal32"], &[]),
    ("XInput", "input", &["xinput1_1", "xinput1_2", "xinput1_3", "xinput1_4", "xinput9_1_0"], &["xinputgetstate"]),
    ("DirectInput", "input", &["dinput8", "dinput"], &["directinput8create"]),
    ("Raw Input", "input", &[], &["getrawinputdata"]),
];

const PACKER_SECTIONS: &[&str] = &[
    ".vmp0", ".vmp1", ".vmp2", ".themida", ".winlice", ".arxan", ".bind", ".enigma1", ".enigma2", ".aspack", ".adata", ".upx0", ".upx1",
    "upx0", "upx1", ".petite", ".nsp0", ".nsp1", ".mpress1", ".mpress2", ".svmp", ".denuvo", ".xtls", ".boom", ".perplex", ".securom",
    ".sforce", ".stxt371", ".stxt774", "pec1", "pec2", "!epack",
];
const PROTECTOR_STRINGS: &[(&str, &str)] = &[
    ("denuvo", "Denuvo"), ("vmprotect", "VMProtect"), ("themida", "Themida"), ("arxan", "Arxan"), ("securom", "SecuROM"),
    ("safedisc", "SafeDisc"), ("starforce", "StarForce"), ("easyanticheat", "Easy Anti-Cheat"), ("easy anti-cheat", "Easy Anti-Cheat"),
    ("battleye", "BattlEye"), ("punkbuster", "PunkBuster"), ("xigncode", "XIGNCODE"), ("npggnt", "nProtect GameGuard"),
];
const DEBUGGER_IMPORTS: &[&str] = &["IsDebuggerPresent", "CheckRemoteDebuggerPresent", "NtQueryInformationProcess", "NtSetInformationThread", "OutputDebugStringA", "OutputDebugStringW"];

pub struct Haystack {
    pub lower: Vec<u8>,
}
impl Haystack {
    pub fn new(data: &[u8]) -> Haystack {
        Haystack { lower: data.to_ascii_lowercase() }
    }
    /// Number of occurrences (capped at 100,000) and the first offset.
    pub fn count(&self, needle: &str) -> (usize, Option<usize>) {
        let f = memchr::memmem::Finder::new(needle.as_bytes());
        let mut it = f.find_iter(&self.lower);
        let first = it.next();
        (if first.is_some() { 1 + it.take(99_999).count() } else { 0 }, first)
    }
    /// Text after the first `prefix` (case folded) up to a space, NUL or 24 characters.
    pub fn version_after(&self, prefix: &str, data: &[u8]) -> Option<String> {
        let (_, off) = self.count(prefix);
        let s = &data[off? + prefix.len()..];
        let v: String = s.iter().take(24).take_while(|&&b| b.is_ascii_digit() || b == b'.').map(|&b| b as char).collect();
        let v = v.trim_end_matches('.').to_string();
        if v.is_empty() { None } else { Some(v) }
    }
}

fn dll_stem(dll: &str) -> String {
    let l = dll.to_ascii_lowercase();
    l.strip_suffix(".dll").unwrap_or(&l).to_string()
}

pub fn middleware(pe: &Pe, data: &[u8], hay: &Haystack) -> Vec<Value> {
    let mut out = vec![];
    for (name, cat, strong, weak) in MIDDLEWARE {
        let mut ev = vec![];
        let mut strong_hit = false;
        for n in *strong {
            let (c, _) = hay.count(n);
            if c > 0 {
                strong_hit = true;
                ev.push(json!({"kind": "string", "needle": n, "count": c}));
            }
        }
        let mut weak_hits = 0;
        for n in *weak {
            let (c, _) = hay.count(n);
            if c > 0 {
                weak_hits += 1;
                ev.push(json!({"kind": "string", "needle": n, "count": c, "weak": true}));
            }
        }
        for i in pe.imports.iter().chain(&pe.delay_imports) {
            let st = dll_stem(&i.dll);
            if strong.iter().any(|n| n.trim_end_matches(".dll") == st || st.starts_with(n.trim_end_matches(".dll")) && n.contains("steam_api")) {
                strong_hit = true;
                ev.push(json!({"kind": "import", "dll": i.dll}));
            }
        }
        if strong_hit || weak_hits >= 2 {
            let mut v = json!({"name": name, "category": cat, "confidence": if strong_hit { "strong" } else { "weak" }, "evidence": ev});
            let ver = match *name {
                "Lua" => hay.version_after("lua 5.", data).map(|v| format!("5.{v}")),
                "zlib" => hay.version_after(" inflate ", data),
                _ => None,
            };
            if let Some(ver) = ver {
                v["version"] = json!(ver);
            }
            out.push(v);
        }
    }
    out
}

pub fn apis(pe: &Pe, hay: &Haystack) -> Vec<Value> {
    let mut out = vec![];
    for (name, cat, dlls, strs) in APIS {
        let mut ev = vec![];
        for i in pe.imports.iter().chain(&pe.delay_imports) {
            if dlls.contains(&dll_stem(&i.dll).as_str()) {
                ev.push(json!({"kind": "import", "dll": i.dll}));
            }
        }
        for n in *strs {
            let (c, _) = hay.count(n);
            if c > 0 {
                ev.push(json!({"kind": "string", "needle": n, "count": c}));
            }
        }
        for d in *dlls {
            // The DLL loaded by name at run time.
            if !ev.iter().any(|e| e["kind"] == "import") {
                let (c, _) = hay.count(&format!("{d}.dll"));
                if c > 0 {
                    ev.push(json!({"kind": "string", "needle": format!("{d}.dll"), "count": c}));
                }
            }
        }
        if !ev.is_empty() {
            let via = if ev.iter().any(|e| e["kind"] == "import") { "static import" } else { "string only (loaded at run time or unused)" };
            out.push(json!({"name": name, "category": cat, "via": via, "evidence": ev}));
        }
    }
    out
}

/// Toolchain and runtime hints from the import list and CodeView record.
pub fn runtime_hints(pe: &Pe) -> Vec<String> {
    let mut h = vec![];
    let dlls: Vec<String> = pe.imports.iter().map(|i| dll_stem(&i.dll)).collect();
    for d in &dlls {
        if d.starts_with("vcruntime") || d.starts_with("msvcp") || d.starts_with("msvcr") || d.starts_with("api-ms-win-crt") || d == "ucrtbase" {
            let s = format!("MSVC runtime: {d}.dll");
            if !h.contains(&s) {
                h.push(s);
            }
        }
    }
    for n in ["__CxxFrameHandler3", "__CxxFrameHandler4", "__C_specific_handler", "__intrinsic_setjmp", "_setjmp3"] {
        if pe.imports_any_name(n) {
            h.push(format!("imports {n}"));
        }
    }
    if let Some(cv) = &pe.codeview {
        h.push(format!("CodeView PDB reference: {} (the PDB itself is not in the exe)", cv.pdb_file));
    }
    if pe.dir("14").0 != 0 {
        h.push("CLR header present: managed (.NET) image".into());
    }
    h
}

/// Anti-tamper indicators. Read-only: this reports what is visible and never removes or bypasses anything.
pub fn anti_tamper(pe: &Pe, hay: &Haystack) -> Value {
    let mut ind: Vec<Value> = vec![];
    let mut add = |sev: &str, kind: &str, detail: String| ind.push(json!({"severity": sev, "kind": kind, "detail": detail}));
    for s in &pe.sections {
        let ln = s.name.to_ascii_lowercase();
        if PACKER_SECTIONS.contains(&ln.as_str()) {
            add("warn", "protector-section-name", format!("section {} is a name used by packers/protectors", s.name));
        }
        if s.executable() {
            if s.entropy.map_or(false, |e| e > 7.2) {
                add("warn", "high-entropy-code", format!("executable section {} entropy {:.2} (packed or encrypted code)", s.name, s.entropy.unwrap()));
            }
            if s.raw_size == 0 && s.virtual_size > 0 {
                add("warn", "fill-only-code", format!("executable section {} has no file data but {} virtual bytes (runtime-filled code)", s.name, s.virtual_size));
            } else if s.virtual_size as u64 > 1 << 20 && s.virtual_size as u64 > s.raw_size as u64 * 4 {
                add("warn", "code-expands-at-load", format!("executable section {} is {} bytes in the file but {} in memory", s.name, s.raw_size, s.virtual_size));
            }
        }
    }
    if let Some(s) = pe.section_of(pe.entry_rva) {
        if !s.executable() {
            add("warn", "entry-outside-code", format!("entry point is in non-executable section {}", s.name));
        } else if pe.sections.iter().filter(|x| x.executable()).count() > 1 && pe.sections.iter().find(|x| x.executable()).map(|x| x.name != s.name).unwrap_or(false) {
            add("info", "entry-not-in-first-code-section", format!("entry point is in {}", s.name));
        }
    } else {
        add("warn", "entry-unmapped", "entry point RVA is in no section".into());
    }
    if !pe.tls_callbacks.is_empty() {
        let outside = pe.tls_callbacks.iter().filter(|&&v| {
            let rva = v.wrapping_sub(pe.image_base) as u32;
            pe.section_of(rva).map_or(true, |s| !s.executable())
        }).count();
        let sev = if outside > 0 || pe.tls_callbacks.len() > 3 { "warn" } else { "info" };
        add(sev, "tls-callbacks", format!("{} TLS callback(s) run before the entry point{}", pe.tls_callbacks.len(), if outside > 0 { "; some outside code sections" } else { "" }));
    }
    let (_, sec) = pe.dir("security");
    if sec > 0 {
        add("info", "authenticode-signature", format!("{sec} bytes of certificate data; a modified copy of this exe would not verify"));
    }
    for (needle, label) in PROTECTOR_STRINGS {
        let (c, _) = hay.count(needle);
        if c > 0 {
            add("warn", "protector-string", format!("{label}: {c} occurrence(s) of its name in the file (may be a plain mention)"));
        }
    }
    let dbg: Vec<&str> = DEBUGGER_IMPORTS.iter().copied().filter(|n| pe.imports_any_name(n)).collect();
    if !dbg.is_empty() {
        add("info", "debugger-checks", format!("imports {} (common in ordinary runtimes)", dbg.join(", ")));
    }
    if pe.imports_any_name("SteamAPI_RestartAppIfNecessary") || hay.count("steamapi_restartappifnecessary").0 > 0 {
        add("info", "steam-launch-check", "SteamAPI_RestartAppIfNecessary is referenced (Steam launch check)".into());
    }
    let level = if ind.iter().any(|i| i["severity"] == "warn") { "review" } else if ind.is_empty() { "none-observed" } else { "info-only" };
    json!({"level": level, "indicators": ind,
        "note": "Indicators only. This tool never removes, patches or bypasses a protection; a game with a protection needs the owner's decision first."})
}

pub fn exec_sections(pe: &Pe) -> Vec<&Section> {
    pe.sections.iter().filter(|s| s.executable()).collect()
}
