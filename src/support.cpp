#include "support.h"

#ifdef _WIN32

#include <windows.h>
#include <bcrypt.h>
#include <fcntl.h>
#include <io.h>
#include <knownfolders.h>
#include <shlobj.h>

#include <cstdio>
#include <cstdlib>
#include <cwctype>
#include <vector>

#include "report.h"
#include "runtime/log.h"
#include "runtime/platform.h"
#include "x86/runtime.h"

namespace ffxii::support {
namespace {

namespace fs = std::filesystem;

constexpr const wchar_t* kTitle = L"FFXII Recomp";
constexpr const char* kGameSha256 = "73461d0896204b1c259c52f61aef4efbc95a2ffc388cadb36493d5d1d89721f8";

bool EnvOn(const char* name) {
  const char* e = std::getenv(name);
  return e && *e && *e != '0';
}

std::wstring Wide(const std::string& s) {
  const int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), nullptr, 0);
  std::wstring w(size_t(n), 0);
  MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), w.data(), n);
  return w;
}

std::string Sha256(const fs::path& path) {
  std::FILE* f = _wfopen(path.c_str(), L"rb");
  if (!f) return {};
  BCRYPT_ALG_HANDLE alg = nullptr;
  BCRYPT_HASH_HANDLE hash = nullptr;
  std::string out;
  if (BCryptOpenAlgorithmProvider(&alg, BCRYPT_SHA256_ALGORITHM, nullptr, 0) >= 0 &&
      BCryptCreateHash(alg, &hash, nullptr, 0, nullptr, 0, 0) >= 0) {
    std::vector<unsigned char> buf(1 << 20);
    size_t n;
    while ((n = std::fread(buf.data(), 1, buf.size(), f)) > 0) BCryptHashData(hash, buf.data(), ULONG(n), 0);
    unsigned char digest[32];
    if (!std::ferror(f) && BCryptFinishHash(hash, digest, sizeof digest, 0) >= 0)
      for (unsigned char b : digest) {
        char hex[3];
        std::snprintf(hex, sizeof hex, "%02x", b);
        out += hex;
      }
  }
  if (hash) BCryptDestroyHash(hash);
  if (alg) BCryptCloseAlgorithmProvider(alg, 0);
  std::fclose(f);
  return out;
}

bool IsSave(const std::wstring& name) {
  return name.size() == 9 && name.starts_with(L"FFXII_") && std::iswdigit(name[6]) && std::iswdigit(name[7]) &&
         std::iswdigit(name[8]);
}

void (*g_next_fatal)(const char* msg) = nullptr;

// The process may be in any state here, so the message is shown by a new
// process; this one goes on to write the report and exit.
void OnFatal(const char* msg) {
  static LONG once = 0;
  if (InterlockedExchange(&once, 1) == 0 && (!EnvOn("FFXII_BACKGROUND") || EnvOn("FFXII_CRASH_MESSAGE"))) {
    std::string text = msg ? msg : "unknown error";
    if (text.size() > 300) text.resize(300);
    for (char& ch : text)
      if (ch == '"' || ch == '\n' || ch == '\r') ch = '\'';
    while (!text.empty() && text.back() == '\\') text.pop_back();
    wchar_t exe[MAX_PATH * 4];
    const DWORD n = GetModuleFileNameW(nullptr, exe, DWORD(std::size(exe)));
    if (n && n < std::size(exe)) {
      std::wstring cmd = L"\"" + std::wstring(exe) + L"\" --message \"" + Wide(text) + L"\"";
      STARTUPINFOW si{};
      si.cb = sizeof si;
      PROCESS_INFORMATION pi{};
      if (CreateProcessW(exe, cmd.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) {
        AllowSetForegroundWindow(pi.dwProcessId);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
      }
    }
  }
  if (g_next_fatal) g_next_fatal(msg);
  std::_Exit(3);
}

}  // namespace

void StartLog() {
  DWORD procs[2];
  if (GetConsoleProcessList(procs, 2) != 1) return;  // a terminal's console, or none
  DWORD mode;
  if (!GetConsoleMode(GetStdHandle(STD_ERROR_HANDLE), &mode)) return;  // already redirected
  const fs::path dir = fs::u8path(recomp::platform::ExeDir());
  const fs::path log = dir / "ffxii_recomp.log";
  MoveFileExW(log.c_str(), (dir / "ffxii_recomp.old.log").c_str(), MOVEFILE_REPLACE_EXISTING);
  const int fd = _wopen(log.c_str(), _O_WRONLY | _O_CREAT | _O_TRUNC | _O_BINARY, 0644);
  if (fd >= 0) {
    std::fflush(stdout);
    std::fflush(stderr);
    // FreeConsole closes the console handles by value, so it must come before
    // _dup2 puts the file in their place (a reused handle value would be closed).
    FreeConsole();
    _dup2(fd, _fileno(stdout));
    _dup2(fd, _fileno(stderr));
    _close(fd);
    SetStdHandle(STD_OUTPUT_HANDLE, reinterpret_cast<HANDLE>(_get_osfhandle(_fileno(stdout))));
    SetStdHandle(STD_ERROR_HANDLE, reinterpret_cast<HANDLE>(_get_osfhandle(_fileno(stderr))));
  } else {
    FreeConsole();
  }
  std::fprintf(stderr, "%s\n", SystemLine().c_str());
}

std::string SystemLine() {
  using GetVer = LONG(WINAPI*)(OSVERSIONINFOW*);
  OSVERSIONINFOW os{};
  os.dwOSVersionInfoSize = sizeof os;
  if (auto f = reinterpret_cast<GetVer>(reinterpret_cast<void*>(
          GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion"))))
    f(&os);
  MEMORYSTATUSEX mem{};
  mem.dwLength = sizeof mem;
  GlobalMemoryStatusEx(&mem);
  char cpu[128] = "unknown CPU";
  DWORD size = sizeof cpu;
  RegGetValueA(HKEY_LOCAL_MACHINE, "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString",
               RRF_RT_REG_SZ, nullptr, cpu, &size);
  char line[320];
  std::snprintf(line, sizeof line, "FFXII Recomp %s, Windows %lu.%lu.%lu, %s, %llu MB RAM", kVersion, os.dwMajorVersion,
               os.dwMinorVersion, os.dwBuildNumber, cpu, static_cast<unsigned long long>(mem.ullTotalPhys >> 20));
  return line;
}

void Tell(const std::string& text) {
  std::fprintf(stderr, "%s\n", text.c_str());
  if (!EnvOn("FFXII_BACKGROUND")) MessageBoxW(nullptr, Wide(text).c_str(), kTitle, MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
}

bool IsGameExe(const fs::path& exe) { return Sha256(exe) == kGameSha256; }

bool CheckGameExe(const fs::path& exe) {
  if (EnvOn("FFXII_ANY_EXE")) return true;
  const std::string sha = Sha256(exe);
  if (sha == kGameSha256) return true;
  std::fprintf(stderr, "[game] FFXII_TZA.exe is not the supported Steam version 1.0.4.0: SHA-256 %s\n",
               sha.empty() ? "(cannot read the file)" : sha.c_str());
  if (EnvOn("FFXII_BACKGROUND")) return false;
  return MessageBoxW(nullptr,
                     L"This FFXII_TZA.exe is not the Steam version 1.0.4.0 that this build was made from, so the game "
                     L"will probably crash.\n\nIf you changed or patched the file, restore it in Steam: right-click "
                     L"the game, Properties, Installed Files, Verify integrity of game files.\n\nStart anyway?",
                     kTitle, MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND) == IDYES;
}

void ImportSteamSaves(const std::string& save_dir) {
  const char* e = std::getenv("FFXII_IMPORT_SAVES");
  if (e && *e ? *e == '0' : EnvOn("FFXII_BACKGROUND")) return;
  std::error_code ec;
  const fs::path to = fs::u8path(save_dir);
  for (const auto& f : fs::directory_iterator(to, ec))
    if (IsSave(f.path().filename().wstring())) return;
  PWSTR docs = nullptr;
  if (FAILED(SHGetKnownFolderPath(FOLDERID_Documents, 0, nullptr, &docs))) return;
  const fs::path root = fs::path(docs) / L"My Games" / L"FINAL FANTASY XII THE ZODIAC AGE";
  CoTaskMemFree(docs);
  fs::path best;
  fs::file_time_type newest{};
  for (const auto& profile : fs::directory_iterator(root, ec)) {
    std::error_code pe;
    for (const auto& f : fs::directory_iterator(profile.path(), pe)) {
      if (!IsSave(f.path().filename().wstring())) continue;
      const auto t = f.last_write_time(pe);
      if (best.empty() || t > newest) best = profile.path(), newest = t;
    }
  }
  if (best.empty()) return;
  fs::create_directories(to, ec);
  int copied = 0, failed = 0;
  for (const auto& f : fs::directory_iterator(best, ec)) {
    if (!IsSave(f.path().filename().wstring())) continue;
    // CopyFile keeps the write time, which orders the Load list.
    CopyFileW(f.path().c_str(), (to / f.path().filename()).c_str(), TRUE) ? ++copied : ++failed;
  }
  std::fprintf(stderr, "[saves] first run: copied %d Steam saves (%d failed); the originals are untouched\n", copied, failed);
}

void InstallCrashMessage() {
  if (recomp::g_fatal_report == &OnFatal) return;
  g_next_fatal = recomp::g_fatal_report;
  recomp::g_fatal_report = &OnFatal;
}

int MessageMain(int argc, char** argv) {
  if (argc != 3 || std::string(argv[1]) != "--message") return -1;
  const std::wstring text =
      L"The game stopped because of an error:\n\n" + Wide(argv[2]) +
      L"\n\nSave a report file? It holds the log, your settings and your PC's specs, without your user name. Nothing "
      L"is sent. To have the problem looked at, attach the file to an issue at github.com/finalpantasy/ffxii-recomp.";
  if (MessageBoxW(nullptr, text.c_str(), kTitle, MB_YESNO | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST) == IDYES) {
    const fs::path file = report::Save();
    if (file.empty()) Tell("The report could not be saved in the game's folder.");
    else report::Show(file);
  }
  return 0;
}

}  // namespace ffxii::support

#else

#include <cstdio>

namespace ffxii::support {
void StartLog() {}
bool CheckGameExe(const std::filesystem::path&) { return true; }
bool IsGameExe(const std::filesystem::path&) { return true; }
void ImportSteamSaves(const std::string&) {}
void InstallCrashMessage() {}
int MessageMain(int, char**) { return -1; }
std::string SystemLine() { return std::string("FFXII Recomp ") + kVersion; }
void Tell(const std::string& text) { std::fprintf(stderr, "%s\n", text.c_str()); }
}  // namespace ffxii::support

#endif
