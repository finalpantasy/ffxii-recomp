#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <filesystem>
#include <iostream>
#include <string>

#include "mod_index.h"
#include "mod_lab.h"
#include "luau_mods.h"
#include "native_mods.h"
#include "resource_registry.h"
#include "entry_trace.h"
#include "overrides.h"
#include "quickstart.h"
#include "retail_fixes.h"
#include "audio_options.h"
#include "button_icons.h"
#include "determinism.h"
#include "config_rows.h"
#include "extra_jobs.h"
#include "first_run/code_module.h"
#include "first_run/first_run.h"
#include "render_fx.h"
#include "display_opts.h"
#include "mods_menu.h"
#include "launcher.h"
#include "render_scale.h"
#include "report.h"
#include "save_runtime.h"
#include "settings.h"
#include "support.h"
#include "text_mods.h"
#include "runtime/platform.h"
#include "win32/process.h"
#include "x86/runtime.h"
#include "x86/sse.h"

namespace {

void Usage() {
  std::cerr << "       ffxii_recomp --help | --version | --report [FILE]  (save a file for a bug report)\n"
               "usage: ffxii_recomp --game-dir PATH [--exe PATH] [--exact-sse-flags]\n"
               "         [--mods-dir PATH] [--mods-disable ID,ID] [--profile NAME] [--mods-log] [--mods-watch] [--stable-ids]\n"
               "         [--mods-list] [--no-native-mods]\n"
               "  --mods-watch      reload the mods folder when its files change\n"
               "  --profile NAME    play profile: vanilla (cosmetic mods only), modded (default), classic (PS2 rules pack) or a custom name\n"
               "  --mods-list       print the mods that would load and exit (1 on errors)\n"
               "  --no-native-mods  load no mod DLLs (mod.ini native = ...); scripts still load\n"
               "         [--job-picker list|wheel]\n"
               "  --job-picker M    how mods' added jobs are picked: a list beside the job wheel (default) or wheel pages\n"
               "         [--luau-interp]\n"
               "  --luau-interp     run Luau script mods in the interpreter (no native code)\n"
               "         [--wasm-time-limit MS]\n"
               "  --wasm-time-limit MS  longest one WebAssembly hook call may run in mod code\n"
               "                    before it traps (default 1000, 0 for none; init gets 10x)\n"
               "       ffxii_recomp --mod-lab [--mod-lab-dir PATH] [--mod-lab-port N] [--no-browser]\n"
               "       ffxii_recomp --mod-lab-run [--mod-lab-dir PATH] [--mod-lab-iters N]\n"
               "                    [--mod-lab-reps N] [--mod-lab-only KEY,KEY]\n"
               "  --mod-lab         serve the Mod Lab page (127.0.0.1:8723) and open it: the\n"
               "                    same test mod in each language, timed per hook call\n"
               "  --mod-lab-run     run the lab once and print the results as JSON\n"
               "         [--interp] [--fps-overlay] [--interp-no-pace] [--interp-t T] [-- ARGS...]\n"
               "  --interp          show a blended frame between each two game frames\n"
               "                    (60 Hz game logic, twice the presented frame rate)\n"
               "  --fps-overlay     show frame rate, slowest frame and game ticks per second\n"
               "  --draw-distance K  experimental: far plane x K (1 to 4)\n"
               "  --battery-saver auto|on|off  30 fps and low effects on battery (default auto)\n"
               "  --hd-text on|off  crisper game text at high resolutions (default off)\n"
               "  --no-letterbox    hide the black bars of story scenes (--letterbox shows them)\n"
               "  --interp-no-pace  present the blended and real frame together (testing)\n"
               "  --interp-t T      blend point between the frames, 0..1 (default 0.5)\n"
               "         [--renderer d3d11|vulkan] [--dxvk-dir PATH]\n"
               "  --renderer R      d3d11: the system D3D11 (default, the reference);\n"
               "                    vulkan: the same game through DXVK (D3D11 on Vulkan)\n"
               "  --dxvk-dir PATH   folder with dxvk_d3d11.dll and dxvk_dxgi.dll\n"
               "                    (default <exe dir>/dxvk, then the exe dir)\n"
               "         [--fps N]\n"
               "  --fps N           native frame rate, 60 to 1000 (90, 120, 144, 165, 240), or\n"
               "                    screen for your screen's refresh rate (the default): the game\n"
               "                    updates N times a second at unchanged speed; needs FrameLimit\n"
               "                    60 in the game's settings\n"
               "         [--render-scale S]\n"
               "  --render-scale S  3D scene at S (0.5 to 2.0) of the screen size; above 1.0 supersamples (needs a restart); HUD stays full size\n"
               "         [--shadow-scale K]\n"
               "  --shadow-scale K  shadow map at K (0.5 to 4) times the size the Shadows setting picks (overrides the Config choice)\n"
               "         [--shadow-sharpness N]\n"
               "  --shadow-sharpness N  shadow edges: 0 the original, 1 sharp, 2 hard, 3 soft (overrides the Config choice)\n"
               "         [--char-pbr off|on|high] [--char-pbr-strength S] [--char-pbr-parallax K]\n"
               "  --water-fx off|on      replacement water shading (Config > Water Shader: Maximum; default on)\n"
               "  --char-pbr off|on|high  character shading: the original shaders, GGX highlights, or GGX with parallax depth from mod height maps (overrides the Config choice)\n"
               "  --char-pbr-parallax K  parallax depth for High character shading, 0 to 4 (default 1)\n"
               "  --char-pbr-strength S  strength of the GGX highlights, 0 to 4 (0 matches the original look)\n"
               "         [--subtitle-size 0|1|2] [--subtitle-bg 0|1] [--subtitle-outline 0|1]\n"
               "  --subtitle-size N  story-scene subtitles at 100%, 130% or 150% (overrides the Config choice)\n"
               "  --subtitle-bg N   1 draws a dark box behind story-scene subtitles\n"
               "  --subtitle-outline N  1 gives story-scene subtitles a strong dark outline\n"
               "  --dof MODE        depth of field: off, story (story scenes only), subtle or on\n"
               "         [--sharpen S] [--taa on|off]\n"
               "  --taa on|off      temporal anti-aliasing of the 3D picture (overrides the Config choice)\n"
               "  --sharpen S       sharpen the finished frame, S from 0 (off) to 1 (overrides the Config choice)\n"
               "         [--shader-dedupe on|off]\n"
               "  --shader-dedupe   reuse the driver shader when the game creates the same shader again (default on; ini ShaderDedupe)\n"
               "         [--ao original|gtao|high] [--fog on|off] [--light-shafts on|off]\n"
               "         [--reflections on|off] [--sky on|off] [--hdr off|on|force]\n"
               "  --ao, --fog, --light-shafts, --reflections, --sky  new effects (launcher Graphics tab, Mods menu F5)\n"
               "  --hdr MODE        HDR10 output on an HDR display (force skips the display check)\n"
               "  --hdr-paper N, --hdr-peak N  HDR white and highlight brightness in nits (default 203 and 1000)\n"
               "         [--quick] [--map HEX[:ENT]]\n"
               "         [--build] [--build-dir PATH] [--jobs N]\n"
               "  --build           build the game code from your own copy of the game (needed once), then exit\n"
               "  --build-dir PATH  folder for the built game code, ffxii_code.dll (default: beside the exe)\n"
               "  --jobs N          compile N parts at once (default 0: by processor and free memory)\n"
               "  --launcher        show the launcher window (also when started with no arguments)\n"
               "  --play            start at once with the saved settings and game folder\n"
               "  --retail-fixes on|off  fixes for bugs of the original game (Config > Bug Fixes); --no-retail-fixes = off\n"
               "  --speakers LAYOUT  auto (the device), stereo, 5.1, 7.1 or headphones (3D sound on headphones)\n"
               "  --night-mode on|off  quieter loud sounds, louder quiet ones\n"
               "  --button-icons SET  controller button pictures: xbox, playstation or nintendo (Config > Button Icons)\n"
               "  --deterministic   60 fps with a virtual game clock and fixed RNG seeds from the sync point\n"
               "  --record FILE     write the pad input of each simulation tick (implies --deterministic)\n"
               "  --replay FILE     play a recording back and exit at its end (implies --deterministic)\n"
               "  --state-log FILE  write party, foe and RNG state per tick (--record-ticks N stops after N)\n"
               "  --quick           skip the boot movies and go straight from the title into the newest save\n"
               "  --map HEX[:ENT]   with --quick, load that save into map HEX at entrance ENT (e.g. 1BF:2)\n"
               "         [--fov K]\n"
               "  --fov K           widen the camera view K (0.5 to 2) times; 1 is the original (overrides the Config choice)\n"
               "         [--borderless | --fullscreen | --windowed] [--resolution WxH]\n"
               "  --borderless, --fullscreen, --windowed  screen mode (first run defaults to borderless)\n"
               "  --resolution WxH  render resolution, such as 2560x1440 (first run uses the desktop's)\n"
               "         [--set Name=Value]...\n"
               "  --set Name=Value  override a game setting (repeatable; last one wins)\n"
               "                    examples: Anisotropic=16, Shadow=High, DepthofField=Off,\n"
               "                    ScreenMode=SM_BORDERLESS, Resolution=3840x2160\n"
               "                    enum values also accept their zero-based numeric index\n"
               "       ffxii_recomp --settings-list\n"
               "  --settings-list   print every setting and its accepted values, then exit\n";
}

// The mod loader reads FFXII_MODS_* (src/mods.cpp); a flag sets the same
// variable so launchers need no environment.
void SetSwitch(const char* name, const std::string& value) {
#ifdef _WIN32
  _putenv_s(name, value.c_str());
#else
  setenv(name, value.c_str(), 1);
#endif
}

// A number from lo to hi; false for anything else, so "1,5" or "fast" is an error
// instead of being read as 1 or 0.
bool Number(const std::string& text, double lo, double hi, double& out) {
  char* end = nullptr;
  out = std::strtod(text.c_str(), &end);
  return end != text.c_str() && !*end && out >= lo && out <= hi;
}

// --map: a map id in hex, then an optional ":" and entrance number.
bool MapSpec(const std::string& text) {
  const size_t colon = text.find(':');
  std::string map = text.substr(0, colon);
  if (map.rfind("0x", 0) == 0 || map.rfind("0X", 0) == 0) map.erase(0, 2);
  const std::string ent = colon == std::string::npos ? "0" : text.substr(colon + 1);
  return !map.empty() && map.size() <= 4 && map.find_first_not_of("0123456789abcdefABCDEF") == std::string::npos &&
         !ent.empty() && ent.size() <= 4 && ent.find_first_not_of("0123456789") == std::string::npos;
}

}  // namespace

int main(int argc, char** argv) {
  if (const int rc = ffxii::first_run::WorkerMain(argc, argv); rc != -1) return rc;
  if (const int rc = ffxii::support::MessageMain(argc, argv); rc != -1) return rc;
  ffxii::support::StartLog();
  // --mod-lab / --mod-lab-run: the mod lab page or runner; no game needed.
  if (const int rc = ffxii::modlab::Main(argc, argv, recomp::platform::ExeDir()); rc != -1) return rc;
  std::filesystem::path game_dir;
  std::filesystem::path exe;
  std::string game_args;
  // FFXII never reads the SSE sticky exception flags (no STMXCSR in its
  // code; _controlfp reads only the control bits), so SSE arithmetic runs
  // bare by default. --exact-sse-flags or RECOMP_SSE_EXACT_FLAGS=1 tracks them.
  bool exact_flags = false;
  bool mods_list = false;
  bool settings_list = false;
  // Double-clicked (no arguments) or --launcher: the launcher window first (src/launcher.cpp).
  bool show_launcher = argc == 1 && ffxii::launcher::ShowAtStart();
  bool play_now = false;
  if (const char* e = std::getenv("RECOMP_SSE_EXACT_FLAGS")) exact_flags = *e && *e != '0';
  bool build = false;  // --build
  std::string shader_dedupe;  // --shader-dedupe on|off
  for (int i = 1; i < argc; i++) {
    std::string arg = argv[i];
    if (arg == "--game-dir" && i + 1 < argc) {
      game_dir = argv[++i];
    } else if (arg == "--exe" && i + 1 < argc) {
      exe = argv[++i];
    } else if (arg == "--exact-sse-flags") {
      exact_flags = true;
    } else if (arg == "--borderless" || arg == "--fullscreen" || arg == "--windowed" ||
               (arg == "--resolution" && i + 1 < argc)) {
      const std::string set = arg == "--resolution" ? "Resolution=" + std::string(argv[++i])
                              : arg == "--borderless" ? "ScreenMode=SM_BORDERLESS"
                              : arg == "--fullscreen" ? "ScreenMode=SM_FULLSCREEN"
                                                      : "ScreenMode=SM_WINDOW";
      std::string error;
      if (!ffxii::settings::AddOverride(set, error)) {
        std::cerr << arg << ": " << error << '\n';
        return 2;
      }
    } else if (arg == "--set" && i + 1 < argc) {
      std::string error;
      if (!ffxii::settings::AddOverride(argv[++i], error)) {
        std::cerr << "--set: " << error << '\n';
        return 2;
      }
    } else if (arg == "--mods-dir" && i + 1 < argc) {
      SetSwitch("FFXII_MODS_DIR", argv[++i]);
    } else if (arg == "--mods-disable" && i + 1 < argc) {
      SetSwitch("FFXII_MODS_DISABLE", argv[++i]);
    } else if (arg == "--job-picker" && i + 1 < argc) {
      // extra_jobs.cpp: list beside the job wheel, or wheel pages (overrides JobPicker in the ini).
      const std::string v = argv[++i];
      if (v != "list" && v != "wheel") {
        std::cerr << "--job-picker takes list or wheel\n";
        return 2;
      }
      SetSwitch("FFXII_JOB_PICKER", v);
    } else if (arg == "--profile" && i + 1 < argc) {
      const std::string p = argv[++i];
      if (p.empty() || p.size() > 32 ||
          !std::all_of(p.begin(), p.end(), [](unsigned char c) { return std::isalnum(c) || c == '-' || c == '_'; })) {
        std::cerr << "--profile: use vanilla, modded, classic or a name of letters, digits, - and _\n";
        return 2;
      }
      SetSwitch("FFXII_PROFILE", p.c_str());
    } else if (arg == "--mods-log") {
      SetSwitch("FFXII_MODS_LOG", "1");
    } else if (arg == "--mods-list") {
      mods_list = true;
    } else if (arg == "--settings-list") {
      settings_list = true;
    } else if (arg == "--shader-dedupe" && i + 1 < argc) {
      // SwARc d3d11.cpp shaderdedupe: one driver shader per distinct blob.
      const std::string v = argv[++i];
      if (v != "on" && v != "off") {
        std::cerr << "--shader-dedupe takes on or off\n";
        return 2;
      }
      shader_dedupe = v;
    } else if (arg == "--render-scale" && i + 1 < argc) {
      // src/render_scale.cpp: scene resolution, 0.5 to 2.0 of the screen.
      double s = 0;
      if (!Number(argv[++i], 0.5, 2.0, s)) {
        std::cerr << "--render-scale takes 0.5 to 2.0\n";
        return 2;
      }
      SetSwitch("FFXII_RENDER_SCALE", std::to_string(s));
    } else if (arg == "--shadow-scale" && i + 1 < argc) {
      // SwARc d3d11.cpp: shadow-atlas size multiplier.
      double k = 0;
      if (!Number(argv[++i], 0.5, 4.0, k)) {
        std::cerr << "--shadow-scale takes 0.5 to 4\n";
        return 2;
      }
      SetSwitch("FFXII_D3D_SHADOW_SCALE", std::to_string(k));
    } else if (arg == "--shadow-sharpness" && i + 1 < argc) {
      // SwARc d3d11.cpp: shadow edge filter (0 the game's, 1 half radius, 2 one sample, 3 double radius).
      const std::string v = argv[++i];
      if (v != "0" && v != "1" && v != "2" && v != "3") {
        std::cerr << "--shadow-sharpness takes 0, 1, 2 or 3\n";
        return 2;
      }
      SetSwitch("FFXII_D3D_SHADOW_SHARP", v);
    } else if ((arg == "--subtitle-size" || arg == "--subtitle-bg" || arg == "--subtitle-outline") && i + 1 < argc) {
      // config_rows.cpp / SwARc d3d11.cpp: story-scene subtitle readability (overrides the Config choice).
      const std::string v = argv[++i];
      const bool size = arg == "--subtitle-size";
      if (v != "0" && v != "1" && !(size && v == "2")) {
        std::cerr << arg << (size ? " takes 0, 1 or 2\n" : " takes 0 or 1\n");
        return 2;
      }
      SetSwitch(size ? "FFXII_SUBTITLE_SIZE" : arg == "--subtitle-bg" ? "FFXII_SUBTITLE_BG" : "FFXII_SUBTITLE_OUTLINE", v);
    } else if (arg == "--water-fx" && i + 1 < argc) {
      // config_rows.cpp / SwARc water_fx.cpp: replacement map water shader.
      const std::string v = argv[++i];
      if (v != "off" && v != "on") {
        std::cerr << "--water-fx takes off or on\n";
        return 2;
      }
      SetSwitch("FFXII_WATER_FX", v == "on" ? "1" : "0");
    } else if (arg == "--char-pbr" && i + 1 < argc) {
      // config_rows.cpp / SwARc char_pbr.cpp: GGX character shading (overrides the Config choice).
      const std::string v = argv[++i];
      if (v != "off" && v != "on" && v != "high") {
        std::cerr << "--char-pbr takes off, on or high\n";
        return 2;
      }
      SetSwitch("FFXII_CHAR_PBR", v == "high" ? "2" : v == "on" ? "1" : "0");
    } else if (arg == "--char-pbr-parallax" && i + 1 < argc) {
      const std::string v = argv[++i];
      char* end = nullptr;
      const double k = std::strtod(v.c_str(), &end);
      if (end == v.c_str() || *end || !(k >= 0.0 && k <= 4.0)) {
        std::cerr << "--char-pbr-parallax takes 0 to 4\n";
        return 2;
      }
      SetSwitch("FFXII_CHAR_PBR_PARALLAX", v);
    } else if (arg == "--char-pbr-strength" && i + 1 < argc) {
      const std::string v = argv[++i];
      char* end = nullptr;
      const double k = std::strtod(v.c_str(), &end);
      if (end == v.c_str() || *end || !(k >= 0.0 && k <= 4.0)) {
        std::cerr << "--char-pbr-strength takes 0 to 4\n";
        return 2;
      }
      SetSwitch("FFXII_CHAR_PBR_STRENGTH", v);
    } else if (arg == "--dof" && i + 1 < argc) {
      // config_rows.cpp: depth of field mode (overrides the Config choice).
      const std::string v = argv[++i];
      if (v != "off" && v != "story" && v != "subtle" && v != "on") {
        std::cerr << "--dof takes off, story, subtle or on\n";
        return 2;
      }
      SetSwitch("FFXII_DOF", v);
      std::string error;
      ffxii::settings::AddOverride(std::string("DepthofField=") + (v == "off" ? "Off" : "On"), error);
    } else if (arg == "--taa" && i + 1 < argc) {
      // SwARc motion.cpp: temporal anti-aliasing (overrides the Config choice).
      const std::string v = argv[++i];
      if (v != "on" && v != "off") {
        std::cerr << "--taa takes on or off\n";
        return 2;
      }
      SetSwitch("FFXII_TAA", v == "on" ? "1" : "0");
    } else if (arg == "--sharpen" && i + 1 < argc) {
      // SwARc dxgi.cpp: contrast-adaptive sharpening of the presented frame.
      double s = 0;
      if (!Number(argv[++i], 0.0, 1.0, s)) {
        std::cerr << "--sharpen takes 0 (off) to 1\n";
        return 2;
      }
      SetSwitch("FFXII_SHARPEN", std::to_string(s));
    } else if (const int fx = i + 1 < argc ? ffxii::render_fx::ParseFlag(arg, argv[i + 1]) : -1; fx >= 0) {
      if (!fx) {
        std::cerr << arg << " does not take " << argv[i + 1] << "\n";
        return 2;
      }
      ++i;
    } else if (arg == "--build") {
      build = true;
    } else if (arg == "--build-dir" && i + 1 < argc) {
      ffxii::first_run::SetDir(std::filesystem::u8path(argv[++i]));
    } else if (arg == "--jobs" && i + 1 < argc) {
      double n = 0;
      if (!Number(argv[++i], 0, 64, n) || n != int(n)) {
        std::cerr << "--jobs takes 1 to 64, or 0 to pick by processor and memory\n";
        return 2;
      }
      ffxii::first_run::SetJobs(int(n));
    } else if (arg == "--launcher") {
      show_launcher = true;
    } else if (arg == "--play") {
      // Start at once with the saved settings and game folder (ffxii_recomp.ini GameDir).
      play_now = true;
      show_launcher = false;
    } else if (arg == "--quick") {
      // src/quickstart.cpp: skip the boot movies and press through the title into the newest save.
      SetSwitch("FFXII_QUICK", "1");
    } else if (arg == "--no-retail-fixes") {
      // src/retail_fixes.cpp: run with the original game's bugs, for comparisons.
      SetSwitch("FFXII_RETAIL_FIXES", "0");
    } else if (arg == "--retail-fixes" && i + 1 < argc) {
      // Config > Bug Fixes (src/config_rows.cpp), over the saved choice.
      const std::string v = argv[++i];
      if (v != "on" && v != "off" && v != "1" && v != "0") {
        std::cerr << "--retail-fixes takes on or off\n";
        return 2;
      }
      SetSwitch("FFXII_RETAIL_FIXES", v == "on" || v == "1" ? "1" : "0");
    } else if (arg == "--speakers" && i + 1 < argc) {
      // src/audio_options.cpp, over the saved choice.
      const std::string v = argv[++i];
      if (ffxii::audio_options::FromName(v.c_str()) < 0) {
        std::cerr << "--speakers takes auto, stereo, 5.1, 7.1 or headphones\n";
        return 2;
      }
      SetSwitch("FFXII_SPEAKERS", v);
    } else if (arg == "--night-mode" && i + 1 < argc) {
      const std::string v = argv[++i];
      if (v != "on" && v != "off" && v != "1" && v != "0") {
        std::cerr << "--night-mode takes on or off\n";
        return 2;
      }
      SetSwitch("FFXII_NIGHT_MODE", v == "on" || v == "1" ? "1" : "0");
    } else if (arg == "--button-icons" && i + 1 < argc) {
      // Config > Button Icons (src/button_icons.cpp), over the saved choice.
      const std::string v = argv[++i];
      if (ffxii::button_icons::FromName(v.c_str()) < 0) {
        std::cerr << "--button-icons takes xbox, playstation or nintendo\n";
        return 2;
      }
      SetSwitch("FFXII_BUTTON_ICONS", v.c_str());
    } else if (arg == "--map" && i + 1 < argc) {
      // src/quickstart.cpp: load the save into map HEX (entrance ENT); implies --quick.
      const std::string v = argv[++i];
      if (!MapSpec(v)) {
        std::cerr << "--map takes a map id in hex, with an optional entrance: 1BF or 1BF:2\n";
        return 2;
      }
      SetSwitch("FFXII_QUICK_MAP", v);
    } else if (arg == "--fov" && i + 1 < argc) {
      // src/config_rows.cpp: field of view, as a multiple of the view's width.
      double k = 0;
      if (!Number(argv[++i], 0.5, 2.0, k)) {
        std::cerr << "--fov takes 0.5 to 2\n";
        return 2;
      }
      SetSwitch("FFXII_FOV", std::to_string(k));
    } else if (arg == "--no-overrides") {
      SetSwitch("FFXII_NO_OVERRIDES", "1");
    } else if (arg == "--no-native-mods") {
      SetSwitch("FFXII_MODS_NO_NATIVE", "1");
    } else if (arg == "--luau-interp") {
      SetSwitch("FFXII_LUAU_INTERP", "1");
    } else if (arg == "--wasm-time-limit" && i + 1 < argc) {
      const std::string v = argv[++i];
      if (double ms = 0; !Number(v, 0, 3600000, ms) || v.find_first_not_of("0123456789") != std::string::npos) {
        std::cerr << "--wasm-time-limit takes whole milliseconds, 0 for no limit\n";
        return 2;
      }
      SetSwitch("FFXII_WASM_TIME_LIMIT_MS", v);
    } else if (arg == "--mods-watch") {
      SetSwitch("FFXII_MODS_WATCH", "1");
    } else if (arg == "--stable-ids") {
      SetSwitch("FFXII_STABLE_IDS", "1");
    } else if (arg == "--interp") {
      // SwARc d3d11.cpp/dxgi.cpp: record each frame on deferred contexts and
      // present a blended copy before it.
      SetSwitch("FFXII_D3D_RECORD", "1");
      SetSwitch("FFXII_D3D_INTERP", "1");
    } else if (arg == "--fps-overlay") {
      // SwARc dxgi.cpp: presented fps, slowest frame of the last second and
      // game ticks per second in the top-left corner.
      SetSwitch("FFXII_FPS_OVERLAY", "1");
    } else if (arg == "--draw-distance" && i + 1 < argc) {
      const std::string k = argv[++i];
      if (double v = 0; !Number(k, 1.0, 4.0, v)) {
        std::cerr << "--draw-distance takes 1 to 4\n";
        return 2;
      }
      SetSwitch("FFXII_DRAW_DISTANCE", k);
    } else if (arg == "--battery-saver" && i + 1 < argc) {
      const std::string m = argv[++i];
      if (m != "auto" && m != "on" && m != "off") {
        std::cerr << "--battery-saver takes auto, on or off\n";
        return 2;
      }
      SetSwitch("FFXII_BATTERY_SAVER", m);
    } else if (arg == "--hd-text" && i + 1 < argc) {
      const std::string v = argv[++i];
      if (v != "on" && v != "off") {
        std::cerr << "--hd-text takes on or off\n";
        return 2;
      }
      SetSwitch("FFXII_D3D_HD_TEXT", v == "on" ? "1" : "0");
    } else if (arg == "--no-letterbox" || arg == "--letterbox") {
      // SwARc d3d11.cpp: skip (or draw) the black bars of story scenes.
      SetSwitch("FFXII_D3D_NO_LETTERBOX", arg == "--no-letterbox" ? "1" : "0");
    } else if (arg == "--interp-no-pace") {
      SetSwitch("FFXII_D3D_PACE", "0");
    } else if (arg == "--interp-t" && i + 1 < argc) {
      const std::string v = argv[++i];
      if (double t = 0; !Number(v, 0.0, 1.0, t)) {
        std::cerr << "--interp-t takes 0 to 1\n";
        return 2;
      }
      SetSwitch("FFXII_D3D_INTERP_T", v);
    } else if (arg == "--renderer" && i + 1 < argc) {
      // SwARc dxvk.cpp HostD3d(): which host D3D11 the forwarders call.
      const std::string renderer = argv[++i];
      if (renderer != "d3d11" && renderer != "vulkan") {
        std::cerr << "--renderer takes d3d11 or vulkan\n";
        return 2;
      }
      SetSwitch("FFXII_RENDERER", renderer);
    } else if (arg == "--dxvk-dir" && i + 1 < argc) {
      SetSwitch("FFXII_DXVK_DIR", argv[++i]);
    } else if (arg == "--deterministic") {
      SetSwitch("FFXII_DETERMINISTIC", "1");
    } else if ((arg == "--record" || arg == "--replay" || arg == "--state-log" || arg == "--record-ticks") && i + 1 < argc) {
      // src/determinism.cpp.
      SetSwitch(arg == "--record" ? "FFXII_RECORD" : arg == "--replay" ? "FFXII_REPLAY"
                : arg == "--state-log" ? "FFXII_STATE_LOG" : "FFXII_RECORD_TICKS", argv[++i]);
    } else if (arg == "--fps" && i + 1 < argc) {
      // src/frame_rate.cpp reads FFXII_FPS: updates per second.
      const std::string want = argv[++i];
      double fps = 0;
      if (want != "screen" && (!Number(want.c_str(), 60, 1000, fps) || fps != int(fps))) {
        std::cerr << "--fps takes a whole number from 60 to 1000, or screen\n";
        return 2;
      }
      SetSwitch("FFXII_FPS", want == "screen" ? want : std::to_string(int(fps)));
    } else if (arg == "--") {
      for (int j = i + 1; j < argc; j++) {
        if (!game_args.empty()) game_args += ' ';
        game_args += argv[j];
      }
      break;
    } else if (arg == "--report") {
      // A report file for a bug report (src/report.h), then exit.
      const std::string to = i + 1 < argc && argv[i + 1][0] != '-' ? argv[++i] : "";
      const std::filesystem::path file = ffxii::report::Save(to);
      if (file.empty()) {
        std::cerr << "the report could not be written\n";
        return 1;
      }
      std::cout << file.string() << "\n";
      return 0;
    } else if (arg == "--version") {
      std::cout << "FFXII Recomp " << ffxii::support::kVersion << "\n";
      return 0;
    } else if (arg == "--help" || arg == "-h") {
      Usage();
      return 0;
    } else {
      Usage();
      return 2;
    }
  }
#if defined(__x86_64__)
  recomp::sse::g_lazy_flags = !exact_flags && recomp::sse::kNativeSse;
  if (recomp::sse::g_lazy_flags) recomp::sse::EnsureHostMxcsr();
#endif
  if (settings_list) {
    std::cout << ffxii::settings::List();
    return 0;
  }
  if (game_dir.empty()) game_dir = std::filesystem::u8path(ffxii::launcher::SavedGameDir());
  if (exe.empty() && !game_dir.empty()) exe = game_dir / "x64" / "FFXII_TZA.exe";
  if (build) {
    if (!std::filesystem::is_regular_file(exe)) {
      std::cerr << "FFXII_TZA.exe was not found; pass --game-dir PATH\n";
      return 2;
    }
    return ffxii::first_run::Console(exe);
  }
  // The game code is built from the player's copy on the first start; the launcher does it.
  if (!mods_list && !ffxii::first_run::Ready()) {
    if (const char* bg = std::getenv("FFXII_BACKGROUND"); bg && *bg && *bg != '0') {
      std::cerr << "the game code is not built yet: run ffxii_recomp --build\n";
      return 2;
    }
    show_launcher = true;
  }
#ifdef _WIN32
  // No game folder found: show the launcher so the player can pick one.
  if (!mods_list && !play_now && !ffxii::launcher::IsGameDir(reinterpret_cast<const char*>(game_dir.u8string().c_str()))) show_launcher = true;
  if (show_launcher && !mods_list) {
    // The Mods tab shows and saves the play profile's own list of mods that are off.
    if (const std::string p = ffxii::config_rows::IniValue("Profile"); !std::getenv("FFXII_PROFILE") && !p.empty())
      ffxii::mods::SetProfile(p);
    const ffxii::launcher::Choice choice = ffxii::launcher::Run(reinterpret_cast<const char*>(game_dir.u8string().c_str()));
    if (!choice.play) return 0;
    if (game_dir != std::filesystem::u8path(choice.game_dir)) exe.clear();
    game_dir = std::filesystem::u8path(choice.game_dir);
    if (choice.quick) SetSwitch("FFXII_QUICK", "1");
  }
#endif
  // Shader dedupe (analysis/engine-perf-lane.md): on unless the flag or the ini
  // (ShaderDedupe = 0) turns it off; FFXII_D3D_SHADER_DEDUPE, if set, wins.
  if (!std::getenv("FFXII_D3D_SHADER_DEDUPE")) {
    if (shader_dedupe.empty()) shader_dedupe = ffxii::config_rows::IniValue("ShaderDedupe") == "0" ? "off" : "on";
    if (shader_dedupe == "off") SetSwitch("FFXII_D3D_SHADER_DEDUPE", "0");
  }
  if (game_dir.empty()) {
    Usage();
    return 2;
  }
  if (mods_list) {
    // For launchers: the mods the game would load, which file each one
    // serves, conflicts and manifest errors, without starting the game.
    const char* dir = std::getenv("FFXII_MODS_DIR");
    // The saved profile and its off list, as a normal start applies them.
    if (const std::string p = ffxii::config_rows::IniValue("Profile"); !std::getenv("FFXII_PROFILE") && !p.empty())
      ffxii::mods::SetProfile(p);
    const char* flag = std::getenv("FFXII_MODS_DISABLE");
    const std::string off =
        flag ? flag : ffxii::config_rows::IniValue(ffxii::mods::DisabledKey(ffxii::mods::Profile()));
    const std::string root = ffxii::mods::ResolveRoot(dir ? dir : "", recomp::platform::ExeDir(),
                                                      game_dir.string());
    const ffxii::mods::Index index =
        ffxii::mods::Build(root, ffxii::mods::ParseIdList(off));
    // Text merging reads the originals from the archive.
    ffxii::vbf::Archive archive;
    std::string verr;
    if ((!index.copies.empty() || !index.patches.empty()) &&
        !archive.Open((game_dir / "FFXII_TZA.vbf").string(), verr))
      std::cout << "archive: " << verr << '\n';
    ffxii::text::ResourceRegistry resources;
    const char* stable = std::getenv("FFXII_STABLE_IDS");
    const bool stable_ids = stable && *stable && *stable != '0';
    std::string resource_error;
    if (stable_ids && !resources.Load(root + "/resource-ids.ini", resource_error)) {
      std::cout << "resource registry: " << resource_error << '\n';
      return 1;
    }
    const ffxii::text::ModTextMerges text =
        ffxii::text::MergeModText(index, archive, stable_ids ? &resources : nullptr);
    if (stable_ids && !resources.Save(root + "/resource-ids.ini", resource_error)) {
      std::cout << "resource registry: " << resource_error << '\n';
      return 1;
    }
    std::cout << "mods folder: " << root << '\n' << index.Report() << text.report;
    return index.errors.empty() && text.problems == 0 ? 0 : 1;
  }
  if (exe.empty()) exe = game_dir / "x64" / "FFXII_TZA.exe";
  if (!std::filesystem::is_regular_file(exe)) {
    ffxii::support::Tell("FFXII_TZA.exe was not found in the game folder: " + exe.string());
    return 2;
  }
  if (!ffxii::support::CheckGameExe(exe)) return 2;

  ffxii::display_opts::ApplyBatterySaverEnv();
  ffxii::config_rows::ApplyIni();
  recomp::win32::GameConfig game;
  game.id = "ffxii";
  game.guest_dir = "C:\\Games\\FFXII";
  game.exe_name = "FFXII_TZA.exe";
  // The game opens its archive as "../FFXII_TZA.vbf", relative to x64.
  game.exe_dir = "x64";
  game.file_closed = [](const std::string& path, bool write) {
    ffxii::save::FileClosed(path, write);
    ffxii::display_opts::GameFileClosed(path, write);
  };
  game.file_sync = &ffxii::save::FileClosed;
  game.before_entry = [] {
    ffxii::code::Sync();
    ffxii::support::InstallCrashMessage();
    ffxii::support::ImportSteamSaves(ffxii::config_rows::SaveFolder(recomp::DataDir()));
    // Needs the data folder, which exists only once the process is set up.
    ffxii::display_opts::ApplyBatterySaver(
        ffxii::config_rows::SaveFolder(recomp::DataDir()) + "/GameSetting.ini");
    ffxii::render_scale::ResolveSupersample();
    ffxii::luau::SetSettingsHandlers(&ffxii::settings::Read, &ffxii::settings::Write);
    if (!ffxii::settings::Install()) std::exit(1);
    ffxii::save::Install();
    ffxii::determinism::Install();
    ffxii::entry_trace::Install();
    ffxii::overrides::Install();
    ffxii::retail_fixes::Install();
    ffxii::button_icons::Install();
    ffxii::audio_options::Install();
    ffxii::quickstart::Install();
    ffxii::render_scale::Install();
    ffxii::config_rows::Install();
    ffxii::extra_jobs::Install();
    ffxii::display_opts::InstallDrawDistance();
#if defined(_WIN32)
    ffxii::mods_menu::Install();
#endif
    ffxii::LoadNativeModules();
  };
  if (!ffxii::first_run::Ready()) {
    ffxii::support::Tell("The game code is not built yet. Start the launcher and press Build.");
    return 2;
  }
  return recomp::RunProcess(game, exe.string(), game_dir.string(), game_args);
}
