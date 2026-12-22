#include "first_run.h"

#include <windows.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <fstream>
#include <iterator>
#include <mutex>
#include <thread>
#include <vector>

#include "../support.h"
#include "code_compiler.h"
#include "code_module.h"
#include "runtime/platform.h"

// SwARc tools/lifter_x86/main.cpp, built into this exe (CMakeLists.txt).
int ffxii_translate_main(int argc, char** argv);

extern "C" {
// payload.S (cmake/payload.cmake): what the build needs besides the player's game.
struct FfxiiPayload {
  const char* name;
  const char* data;
  const char* end;
};
extern const FfxiiPayload ffxii_payload[];
extern const char ffxii_payload_id[];
}

namespace ffxii::first_run {
namespace {

namespace fs = std::filesystem;
using Clock = std::chrono::steady_clock;

constexpr uint64_t kDiskNeeded = 1500ull << 20;
constexpr uint64_t kMemoryPerJob = 900ull << 20;

fs::path g_dir;
int g_jobs = 0;
std::mutex g_mu;
Status g_status;
std::thread g_thread;
std::atomic<bool> g_stop{false};

fs::path Dir() { return g_dir.empty() ? fs::u8path(recomp::platform::ExeDir()) : g_dir; }
fs::path Module() { return Dir() / "ffxii_code.dll"; }
fs::path Work() { return Dir() / "ffxii_build"; }

std::string ReadAll(const fs::path& p) {
  std::ifstream f(p, std::ios::binary);
  return {std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>()};
}
bool WriteAll(const fs::path& p, const std::string& text) {
  std::ofstream f(p, std::ios::binary | std::ios::trunc);
  f.write(text.data(), std::streamsize(text.size()));
  return bool(f.flush());
}

// ---- worker processes -------------------------------------------------------

// The compiler recurses deeply, so it runs on a thread with a large stack.
template <typename Fn>
int OnBigStack(Fn fn) {
  struct Box {
    Fn* fn;
    int rc;
  } box{&fn, 1};
  HANDLE t = CreateThread(
      nullptr, 64 << 20,
      [](void* p) -> DWORD {
        Box* b = static_cast<Box*>(p);
        b->rc = (*b->fn)();
        return 0;
      },
      &box, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
  if (!t) return 1;
  WaitForSingleObject(t, INFINITE);
  CloseHandle(t);
  return box.rc;
}

bool Compile(const std::string& source, const std::string& object) {
  std::vector<builder::HeaderFile> headers;
  for (const FfxiiPayload* p = ffxii_payload; p->name; ++p)
    if (!std::strncmp(p->name, "include/", 8)) headers.push_back({p->name + 8, p->data, size_t(p->end - p->data)});
  std::string error;
  const std::string part = object + ".part";
  if (!builder::CompileFile(source, part, headers, 2, error)) {
    std::fprintf(stderr, "%s: %s\n", source.c_str(), error.c_str());
    return false;
  }
  std::error_code ec;
  fs::rename(part, object, ec);
  if (ec) std::fprintf(stderr, "%s: %s\n", object.c_str(), ec.message().c_str());
  return !ec;
}

int LinkModule() {
  // The id also marks the module as finished: it is linked in last.
  if (!WriteAll("id.cpp", "extern \"C\" { extern const char ffxii_code_id[]; const char ffxii_code_id[] = \"" +
                              std::string(ffxii_payload_id) + "\"; }\n") ||
      !Compile("id.cpp", "id.o"))
    return 1;
  std::vector<std::string> args = {"-lldmingw", "-dll", "-nodefaultlib", "-noimplib", "-machine:x64", "-entry:DllMain",
                                   "-export:ffxii_code_module", "-out:ffxii_code.dll", "id.o"};
  for (const FfxiiPayload* p = ffxii_payload; p->name; ++p)
    if (!std::strncmp(p->name, "glue/", 5)) {
      const std::string name = std::string("glue_") + (p->name + 5) + ".o";
      if (!WriteAll(name, std::string(p->data, p->end))) return 1;
      args.push_back(name);
    }
  std::vector<std::string> objects;
  for (const auto& f : fs::directory_iterator("obj"))
    if (f.path().extension() == ".o") objects.push_back("obj/" + f.path().filename().string());
  std::sort(objects.begin(), objects.end());
  args.insert(args.end(), objects.begin(), objects.end());
  std::string error;
  if (builder::Link(args, error)) return 0;
  std::fprintf(stderr, "link: %s\n", error.c_str());
  return 1;
}

int Translate(const char* game_exe) {
  std::error_code ec;
  fs::create_directories("maps", ec);
  for (const FfxiiPayload* p = ffxii_payload; p->name; ++p)
    if (!std::strncmp(p->name, "maps/", 5)) {
      std::string text(p->data, p->end);
      std::erase(text, '\r');  // the translator rejects CRLF lines
      if (!WriteAll(p->name, text)) return 1;
    }
  std::string a[] = {"translate", "--exe", game_exe, "--symbols", "maps", "--manifest", "maps/lifter.manifest", "--out", "gen"};
  std::vector<char*> args;
  for (std::string& s : a) args.push_back(s.data());
  args.push_back(nullptr);
  return ffxii_translate_main(int(std::size(a)), args.data());
}

// ---- the build ----------------------------------------------------------------

struct Child {
  HANDLE process = nullptr;
  fs::path source;
  uint64_t size = 0;
};

HANDLE g_job = nullptr;

HANDLE Spawn(const std::wstring& args, DWORD priority = BELOW_NORMAL_PRIORITY_CLASS) {
  wchar_t exe[32768];
  const DWORD n = GetModuleFileNameW(nullptr, exe, DWORD(std::size(exe)));
  if (!n || n >= std::size(exe)) return nullptr;
  if (!g_job) {
    // Workers end with this process, however it ends.
    g_job = CreateJobObjectW(nullptr, nullptr);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION info{};
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetInformationJobObject(g_job, JobObjectExtendedLimitInformation, &info, sizeof info);
  }
  SECURITY_ATTRIBUTES sa{sizeof sa, nullptr, TRUE};
  HANDLE log = CreateFileW((Work() / "build.log").c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa,
                           OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
  STARTUPINFOW si{};
  si.cb = sizeof si;
  if (log != INVALID_HANDLE_VALUE) {
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = si.hStdError = log;
  }
  std::wstring cmd = L"\"" + std::wstring(exe) + L"\" --build-worker " + args;
  PROCESS_INFORMATION pi{};
  const BOOL ok = CreateProcessW(exe, cmd.data(), nullptr, nullptr, TRUE,
                                 CREATE_NO_WINDOW | CREATE_SUSPENDED | priority, nullptr,
                                 Work().c_str(), &si, &pi);
  if (log != INVALID_HANDLE_VALUE) CloseHandle(log);
  if (!ok) return nullptr;
  AssignProcessToJobObject(g_job, pi.hProcess);
  ResumeThread(pi.hThread);
  CloseHandle(pi.hThread);
  return pi.hProcess;
}

int WaitChild(HANDLE h) {
  DWORD code = 1;
  while (WaitForSingleObject(h, 200) == WAIT_TIMEOUT)
    if (g_stop) TerminateProcess(h, 1);
  GetExitCodeProcess(h, &code);
  CloseHandle(h);
  return int(code);
}

int PickJobs() {
  const int cores = std::max(1, int(std::thread::hardware_concurrency()));
  if (g_jobs > 0) return std::min(g_jobs, MAXIMUM_WAIT_OBJECTS);
  MEMORYSTATUSEX mem{};
  mem.dwLength = sizeof mem;
  GlobalMemoryStatusEx(&mem);
  // Leave some memory for Windows and whatever else is open.
  const uint64_t avail = std::min(mem.ullAvailPhys, mem.ullAvailPageFile);
  const uint64_t spare = avail > (1536ull << 20) ? avail - (1536ull << 20) : 0;
  return int(std::clamp<uint64_t>(spare / kMemoryPerJob, 1, uint64_t(std::min(cores, MAXIMUM_WAIT_OBJECTS))));
}

void Set(Phase phase, double fraction, double left = -1) {
  std::lock_guard<std::mutex> lock(g_mu);
  g_status.phase = phase;
  g_status.fraction = fraction;
  g_status.seconds_left = left;
}

std::string LogTail() {
  std::string log = ReadAll(Work() / "build.log");
  while (!log.empty() && (log.back() == '\n' || log.back() == '\r')) log.pop_back();
  if (log.size() > 300) log = "..." + log.substr(log.size() - 300);
  return log;
}

constexpr double kTranslateShare = 0.06, kCompileEnd = 0.98;

// Returns "" on success or stop.
std::string Build(const fs::path& game_exe) {
  Set(Phase::Checking, 0);
  std::error_code ec;
  if (!support::IsGameExe(game_exe))
    return "FFXII_TZA.exe is not the Steam version 1.0.4.0. In Steam, right-click the game, then Properties, Installed "
           "Files, Verify integrity of game files.";
  const fs::path work = Work();
  const std::string id = ffxii_payload_id;
  // state: the id, then the number and total size of the translated files.
  uint64_t total_bytes = 0;
  int total = 0;
  {
    std::ifstream in(work / "state");
    std::string have;
    if (!(in >> have >> total >> total_bytes) || have != id || total <= 0 || !total_bytes) {
      total = 0;
      fs::remove_all(work, ec);
    }
  }
  fs::create_directories(work / "obj", ec);
  if (ec || !WriteAll(work / "test", "1"))
    return "This folder cannot be written to. Move the program to a folder of your own, such as Games in your user folder.";
  fs::remove(work / "test", ec);
  const fs::space_info space = fs::space(work, ec);
  if (!ec && !total && space.available < kDiskNeeded)
    return "The build needs 1.5 GB of free disk space here, and " + std::to_string(space.available >> 20) + " MB are free.";

  if (!total) {
    // One thread, so it does not need to give way to other programs.
    HANDLE h = Spawn(L"translate \"" + game_exe.wstring() + L"\"", NORMAL_PRIORITY_CLASS);
    if (!h) return "The build could not start (Windows error " + std::to_string(GetLastError()) + ").";
    std::atomic<bool> over{false};
    std::thread tick([&] {
      const auto t0 = Clock::now();
      while (!over) {
        const double t = std::chrono::duration<double>(Clock::now() - t0).count();
        Set(Phase::Translating, kTranslateShare * (1 - std::exp(-t / 45)));
        std::this_thread::sleep_for(std::chrono::milliseconds(200));
      }
    });
    const int rc = WaitChild(h);
    over = true;
    tick.join();
    if (g_stop) return {};
    if (rc) return "Reading the game failed. " + LogTail();
    for (const auto& f : fs::directory_iterator(work / "gen", ec))
      if (f.path().extension() == ".cpp") ++total, total_bytes += f.file_size(ec);
    if (!total) return "Reading the game produced nothing. " + LogTail();
    if (!WriteAll(work / "state", id + " " + std::to_string(total) + " " + std::to_string(total_bytes) + "\n"))
      return "The disk is full or cannot be written to.";
  }

  // Compile, largest first, so the last ones do not hold everything up.
  std::vector<Child> todo;
  uint64_t left_bytes = 0;
  for (const auto& f : fs::directory_iterator(work / "gen", ec)) {
    if (f.path().extension() != ".cpp") continue;
    if (fs::exists(work / "obj" / f.path().filename().replace_extension(".o"), ec)) {
      fs::remove(f.path(), ec);
      continue;
    }
    todo.push_back({nullptr, f.path(), f.file_size(ec)});
    left_bytes += todo.back().size;
  }
  std::sort(todo.begin(), todo.end(), [](const Child& a, const Child& b) { return a.size < b.size; });
  {
    std::lock_guard<std::mutex> lock(g_mu);
    g_status.total = total;
    g_status.done = total - int(todo.size());
  }
  int jobs = PickJobs(), failures = 0;
  std::fprintf(stderr, "[build] %d of %d parts to compile, %d at a time\n", int(todo.size()), total, jobs);
  const uint64_t start_bytes = left_bytes;
  const auto t0 = Clock::now();
  std::vector<Child> running;
  std::string error;
  while ((!todo.empty() || !running.empty()) && !g_stop && error.empty()) {
    while (!todo.empty() && int(running.size()) < jobs) {
      Child c = todo.back();
      const std::wstring stem = c.source.stem().wstring();
      c.process = Spawn(L"compile gen/" + stem + L".cpp obj/" + stem + L".o");
      if (!c.process) {
        if (running.empty()) error = "A build step could not start (Windows error " + std::to_string(GetLastError()) + ").";
        break;
      }
      todo.pop_back();
      running.push_back(c);
    }
    std::vector<HANDLE> handles;
    for (const Child& c : running) handles.push_back(c.process);
    if (!handles.empty()) WaitForMultipleObjects(DWORD(handles.size()), handles.data(), FALSE, 250);
    for (size_t i = 0; i < running.size();) {
      if (WaitForSingleObject(running[i].process, 0) != WAIT_OBJECT_0) {
        ++i;
        continue;
      }
      DWORD code = 1;
      GetExitCodeProcess(running[i].process, &code);
      CloseHandle(running[i].process);
      Child c = running[i];
      c.process = nullptr;
      running.erase(running.begin() + long(i));
      if (code) {
        // Usually memory: try again with fewer at once.
        std::fprintf(stderr, "[build] %s failed (exit %lu)\n", c.source.filename().string().c_str(), code);
        if (++failures > 6) {
          error = "Compiling failed. Close other programs to free memory, then try again. " + LogTail();
          break;
        }
        jobs = std::max(1, jobs / 2);
        todo.push_back(c);
        continue;
      }
      fs::remove(c.source, ec);  // the source is not needed again
      left_bytes -= c.size;
      std::lock_guard<std::mutex> lock(g_mu);
      ++g_status.done;
    }
    const double elapsed = std::chrono::duration<double>(Clock::now() - t0).count();
    const uint64_t worked = start_bytes - left_bytes;
    const double f = 1.0 - double(left_bytes) / double(total_bytes);
    // Files under way count for nothing yet, so wait for a few before giving a time.
    const double eta = worked > start_bytes / 50 ? elapsed * double(left_bytes) / double(worked) : -1;
    Set(Phase::Compiling, kTranslateShare + (kCompileEnd - kTranslateShare) * f, eta);
  }
  for (const Child& c : running) {
    TerminateProcess(c.process, 1);
    WaitForSingleObject(c.process, 5000);
    CloseHandle(c.process);
  }
  if (g_stop || !error.empty()) return error;

  Set(Phase::Linking, kCompileEnd, 5);
  HANDLE h = Spawn(L"link");
  if (!h || WaitChild(h)) return g_stop ? "" : "Putting the parts together failed. " + LogTail();
  if (!MoveFileExW((work / "ffxii_code.dll").c_str(), Module().c_str(), MOVEFILE_REPLACE_EXISTING))
    return "ffxii_code.dll could not be replaced. Close the game if it is running, then try again.";
  fs::remove_all(work, ec);
  return {};
}

void Run(fs::path game_exe) {
  SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);  // no sleep half way
  std::string error;
  try {
    error = Build(game_exe);
  } catch (const std::exception& e) {
    error = e.what();
  }
  SetThreadExecutionState(ES_CONTINUOUS);
  if (error.empty() && !g_stop) {
    std::string why;
    if (!code::Load(Module(), ffxii_payload_id, why)) error = why;
  }
  std::lock_guard<std::mutex> lock(g_mu);
  g_status.seconds_left = -1;
  g_status.error = error;
  g_status.phase = g_stop ? Phase::Stopped : error.empty() ? Phase::Done : Phase::Failed;
  if (g_status.phase == Phase::Done) g_status.fraction = 1;
  std::fprintf(stderr, "[build] %s\n", g_stop ? "stopped" : error.empty() ? "finished" : error.c_str());
}

}  // namespace

int WorkerMain(int argc, char** argv) {
  if (argc < 3 || std::strcmp(argv[1], "--build-worker")) return -1;
  SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
  const std::string step = argv[2];
  int rc = 2;
  if (step == "translate" && argc == 4) rc = Translate(argv[3]);
  else if (step == "compile" && argc == 5) rc = OnBigStack([&] { return Compile(argv[3], argv[4]) ? 0 : 1; });
  else if (step == "link" && argc == 3) rc = OnBigStack([] { return LinkModule(); });
  std::fflush(stdout);
  std::fflush(stderr);
  std::_Exit(rc);  // nothing to tear down, and the engine never started
}

void SetDir(const fs::path& dir) {
  std::error_code ec;
  g_dir = fs::absolute(dir, ec);
  fs::create_directories(g_dir, ec);
}
void SetJobs(int jobs) { g_jobs = jobs; }

bool Ready() {
  if (code::Loaded()) return true;
  std::error_code ec;
  if (!fs::is_regular_file(Module(), ec)) return false;
  std::string error;
  if (code::Load(Module(), ffxii_payload_id, error)) return true;
  std::fprintf(stderr, "[build] %s\n", error.c_str());
  return false;
}

bool CanResume() {
  std::ifstream in(Work() / "state");
  std::string id;
  return in >> id && id == ffxii_payload_id;
}

Status Get() {
  std::lock_guard<std::mutex> lock(g_mu);
  return g_status;
}

void Start(const fs::path& game_exe) {
  if (Get().Busy()) return;
  if (g_thread.joinable()) g_thread.join();
  g_stop = false;
  {
    std::lock_guard<std::mutex> lock(g_mu);
    g_status = {};
    g_status.phase = Phase::Checking;
  }
  g_thread = std::thread(Run, game_exe);
}

void Stop() {
  g_stop = true;
  if (g_thread.joinable()) g_thread.join();
}

int Console(const fs::path& game_exe) {
  if (Ready()) {
    std::printf("The game is already built.\n");
    return 0;
  }
  Start(game_exe);
  int last = -1;
  for (;;) {
    const Status s = Get();
    if (!s.Busy()) break;
    if (const int pct = int(s.fraction * 100); pct != last) {
      last = pct;
      std::printf("%3d%%  %s", pct,
                  s.phase == Phase::Compiling ? "building" : s.phase == Phase::Linking ? "finishing" : "reading your game");
      if (s.total) std::printf("  %d of %d", s.done, s.total);
      if (s.seconds_left >= 0) std::printf("  about %d min left", int(s.seconds_left / 60) + 1);
      std::printf("\n");
      std::fflush(stdout);
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(200));
  }
  if (g_thread.joinable()) g_thread.join();
  const Status s = Get();
  if (s.phase == Phase::Done) {
    std::printf("Done. The game is ready to play.\n");
    return 0;
  }
  std::printf("%s\n", s.error.empty() ? "Stopped." : s.error.c_str());
  return 1;
}

}  // namespace ffxii::first_run
