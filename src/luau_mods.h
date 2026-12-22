#pragma once
// Luau script mods: a runtime pack over the native mod API (include/ffxii_mod.h).
//
// A mod declares scripts in its mod.ini:
//
//     id = mymod
//     scripts = main.luau, more.luau     (paths inside the mod folder)
//
// Each mod gets its own sandboxed Luau state (luaL_sandbox: read-only
// libraries, no io, os.execute or require), and its scripts run once at
// load, in the order given. Scripts reach the game through the global
// `ffxii` table; everything goes through the same ffxii_api a native
// module gets, so a script hook sits in the same hook chain:
//
//     ffxii.hook(va, function(cpu, original) ... end) -> true or false
//         cpu.rax ... cpu.r15   registers (numbers), readable and writable
//         original(cpu)         runs the rest of the chain and returns
//         ffxii.ret(cpu)        replaces the function: pops the return address
//       Exactly one of original(cpu) or ffxii.ret(cpu) per call; if the
//       hook errors or does neither, the original runs and the log says so.
//     ffxii.arg(cpu, i)                     argument i (0-3 in registers, then stack)
//     ffxii.xmm_f32(cpu, i), ffxii.set_xmm_f32(cpu, i, v)
//     ffxii.call(cpu, va, a1, ...)          calls a guest function, returns rax
//     ffxii.read_u8/u16/u32/u64/i8/i16/i32/f32/f64(va)
//     ffxii.write_u8/... (va, value)
//     ffxii.log(text), print(...)           one line to the recomp's log
//     ffxii.save.get(key), ffxii.save.set(key, value)
//         nil/boolean/finite number/string/nested tables in this mod's namespace
//     ffxii.settings.get(name)             signed 32-bit value; nil before init
//     ffxii.settings.set(name, value)      enum label/index or signed integer
//     ffxii.save.on_new_game(fn), on_load(fn), on_save(fn)
//         load receives this mod's stored save_version; register at script load
//     ffxii.mod.setting(key)               this mod's mod.ini setting: boolean, number or string
//     ffxii.mod.on_change(fn)              fn(key) after the player changes one (register at load)
//     ffxii.mod.set_setting(key, value)    changes this mod's setting (saved; no on_change)
//     ffxii.ui.notice(text)                a short message over the game for a few seconds
//     ffxii.mod_id, ffxii.game_version
//
// Numbers are doubles, so register and memory values above 2^53 lose low
// bits. Guest addresses (image at 0x120000, heap in the guest arena) fit.
// One mod's hooks run one at a time (a per-mod lock), whatever thread
// calls them. With native code generation (default on x64) Luau compiles
// each script to machine code at load.

#include <cstdint>
#include <functional>
#include <memory>
#include <span>
#include <string>
#include <vector>

#include "ffxii_mod.h"

namespace ffxii::luau {

struct Options {
  bool native = true;  // Luau CodeGen where the host supports it
};

class Mod;  // one mod's Luau state and hooks

using SaveRead = std::function<bool(const std::string&, std::vector<std::uint8_t>&, std::string&)>;
using SaveWrite = std::function<bool(const std::string&, std::span<const std::uint8_t>, std::string&)>;
void SetSaveHandlers(SaveRead read, SaveWrite write);

using SettingRead = std::function<bool(const std::string&, const std::int32_t*&, std::string&)>;
using SettingWrite = std::function<bool(const std::string&, const std::string&, std::string&)>;
void SetSettingsHandlers(SettingRead read, SettingWrite write);

// Mod settings (mod.ini "setting ="): read returns the value as text
// ("on"/"off", a number or a choice). Scripts get ffxii.mod.setting(key) and
// ffxii.mod.on_change(fn(key)), which EmitModSettingChange calls.
using ModSettingRead = std::function<bool(const std::string& mod_id, const std::string& key, std::string& value)>;
void SetModSettingReader(ModSettingRead read);
void EmitModSettingChange(const std::string& mod_id, const std::string& key);
// ffxii.mod.set_setting(key, value) (does not call on_change) and ffxii.ui.notice(text),
// a short message drawn over the game.
using ModSettingWrite = std::function<bool(const std::string& mod_id, const std::string& key, const std::string& value)>;
void SetModSettingWriter(ModSettingWrite write);
using NoticeFn = std::function<void(const std::string& text)>;
void SetNoticeHandler(NoticeFn fn);

// Host services for ffxii.input, ffxii.camera and ffxii.backups. Unset in
// tools without a window; the calls then do nothing and return zero.
struct HostUi {
  std::function<void(bool)> capture;         // hold the game's pad and keys
  std::function<bool()> menu_open;           // the app's own menu is on screen
  std::function<void(int16_t out[7])> pad;   // buttons, lx, ly, rx, ry, lt, rt (XInput)
  std::function<bool(int)> key;              // virtual-key down
  std::function<std::string(const std::string&, bool&)> camera;  // viewer commands
  std::function<void(int)> backups;          // copies of each save slot to keep
};
void SetHostUi(HostUi ui);

// Runs a registered save callback. mod_id is null for all mods; load supplies
// that mod's stored save_version. Calls and logs on the current game thread.
void EmitSaveEvent(const char* event, const char* mod_id, std::uint32_t stored_version);

// Loads and runs one mod's scripts (host paths) against `api` (its
// mod_id names the mod in the log). Returns null and sets err on failure;
// hooks installed before the failure stay.
std::shared_ptr<Mod> Load(const ffxii_api* api, const std::vector<std::string>& files, const Options& opt,
                          std::string& err);

// Loads scripts from source text instead of files (name is the chunk name).
std::shared_ptr<Mod> LoadSource(const ffxii_api* api, const std::string& name, const std::string& source,
                                const Options& opt, std::string& err);

// Runs `source` in the mod's state (the dev port, dev_server.cpp). Every
// Eval shares one sandboxed set of globals, so values a chunk defines stay
// for later chunks. `out` gets what the chunk printed (print, ffxii.log) and
// its return values; false with err on a compile or run error. ffxii.hook
// works here too; a hook stays for the life of the process. Call it from
// the game thread.
bool Eval(const std::shared_ptr<Mod>& mod, const std::string& name, const std::string& source, std::string& out,
          std::string& err);

// True when this build can compile Luau to native code.
bool NativeSupported();

// Releases the mod's state. Its hooks must already be out of every chain
// (the mod lab resets its hook table first); the game never unloads.
void Unload(std::shared_ptr<Mod>& mod);

// Installs the guest range check used by ffxii.read_* and ffxii.write_*;
// a failed check raises a Luau error instead of touching the memory.
void SetRangeCheck(bool (*ok)(uint64_t va, uint64_t len, bool write));

}  // namespace ffxii::luau
