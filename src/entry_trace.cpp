#include "entry_trace.h"

#include <array>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <string>
#include <thread>
#include <utility>

#define RECOMP_LIFT_X64 1
#include "x86/lifted.h"
#include "first_run/code_module.h"

namespace ffxii::entry_trace {
namespace {

constexpr uint32_t kExpectedFunctions = 43312;
std::array<recomp::GuestFn, kExpectedFunctions> g_trace_fns;
std::array<recomp::GuestFn, kExpectedFunctions> g_previous{};
std::array<std::atomic<uint64_t>, kExpectedFunctions> g_calls{};
std::array<uint64_t, kExpectedFunctions> g_vas{};
std::string g_path;
std::atomic<bool> g_stop{false};
uint32_t g_delay = 0;
std::thread g_worker;

template <uint32_t Row>
void Trace(recomp::Ctx& c) {
  g_calls[Row].fetch_add(1, std::memory_order_relaxed);
  if (g_previous[Row]) {
    g_previous[Row](c);
    return;
  }
  ffxii::code::EntrySkip() = Row + 1;
  ffxii::code::Functions()[Row].fn(c);
}

template <uint32_t Offset, std::size_t... Row>
[[gnu::noinline]] void FillTraceFns(std::integer_sequence<std::size_t, Row...>) {
  ((g_trace_fns[Offset + static_cast<uint32_t>(Row)] =
        &Trace<Offset + static_cast<uint32_t>(Row)>), ...);
}

template <uint32_t Offset>
[[gnu::noinline]] void FillAllTraceFns() {
  if constexpr (Offset < kExpectedFunctions) {
    constexpr uint32_t count = Offset + 1024 < kExpectedFunctions ? 1024 : kExpectedFunctions - Offset;
    FillTraceFns<Offset>(std::make_index_sequence<count>{});
    FillAllTraceFns<Offset + 1024>();
  }
}

void Snapshot() {
  if (FILE* f = std::fopen(g_path.c_str(), "w")) {
    std::fprintf(f, "entry\tcalls\n");
    uint64_t reached = 0, calls = 0;
    for (uint32_t i = 0; i < kExpectedFunctions; i++) {
      const uint64_t n = g_calls[i].load(std::memory_order_relaxed);
      if (n) {
        reached++;
        calls += n;
        std::fprintf(f, "%08llX\t%llu\n", (unsigned long long)g_vas[i],
                     (unsigned long long)n);
      }
    }
    std::fclose(f);
    std::fprintf(stderr, "[entry_trace] %llu reached, %llu calls -> %s\n",
                 (unsigned long long)reached, (unsigned long long)calls, g_path.c_str());
  }
}

void StartTracing() {
  for (uint32_t i = 0; i < kExpectedFunctions; i++) {
    g_previous[i] = ffxii::code::EntryHooks()[i].load(std::memory_order_acquire);
    ffxii::code::EntryHooks()[i].store(g_trace_fns[i], std::memory_order_release);
  }
  std::fprintf(stderr, "[entry_trace] tracing %u entries -> %s\n", kExpectedFunctions,
               g_path.c_str());
}

void Run() {
  if (g_delay) {
    std::this_thread::sleep_for(std::chrono::seconds(g_delay));
    StartTracing();
  }
  while (!g_stop.load(std::memory_order_acquire)) {
    std::this_thread::sleep_for(std::chrono::seconds(5));
    Snapshot();
  }
}

struct StopWorker {
  ~StopWorker() {
    g_stop.store(true, std::memory_order_release);
    if (g_worker.joinable()) g_worker.join();
    if (!g_path.empty()) Snapshot();
  }
} g_stop_worker;

}  // namespace

bool Start(const char* path, uint32_t delay) {
  if (!path || !*path || !g_path.empty()) return false;
  if (!ffxii::code::EntryHooks() || ffxii::code::FunctionCount() != kExpectedFunctions) {
    std::fprintf(stderr, "[entry_trace] expected %u entries with entry hooks, found %u\n",
                 kExpectedFunctions, ffxii::code::FunctionCount());
    return false;
  }
  g_path = path;
  const std::filesystem::path parent = std::filesystem::path(g_path).parent_path();
  if (!parent.empty()) std::filesystem::create_directories(parent);
  FillAllTraceFns<0>();
  for (uint32_t i = 0; i < kExpectedFunctions; i++)
    g_vas[i] = ffxii::code::Functions()[i].va;
  ffxii::code::XmmCleanUnsafe()->store(true, std::memory_order_release);
  g_delay = delay > 600 ? 600 : delay;
  if (!g_delay) StartTracing();
  std::fprintf(stderr, "[entry_trace] armed with a %u s delay -> %s\n", g_delay, path);
  g_worker = std::thread(Run);
  return true;
}

void Install() {
  const char* path = std::getenv("FFXII_ENTRY_TRACE");
  if (!path || !*path) return;
  uint32_t delay = 0;
  if (const char* text = std::getenv("FFXII_ENTRY_TRACE_DELAY")) {
    const unsigned long value = std::strtoul(text, nullptr, 0);
    delay = value > 600 ? 600 : static_cast<uint32_t>(value);
  }
  Start(path, delay);
}

}  // namespace ffxii::entry_trace
