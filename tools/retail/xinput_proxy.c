// XINPUT9_1_0.dll stand-in for driving the retail game in compare runs
// (analysis/retail-compare.md). Placed next to FFXII_TZA.exe, it is loaded
// instead of the system DLL.
//
// Without ffxii_pad.txt next to it, every call goes to the system
// xinput1_4.dll and nothing else changes, so a real controller works as
// usual. With the file:
// - pad 0 plays the script and pads 1-3 are absent;
// - the game is muted from inside its own process: every audio session of
//   this process on every active output device, checked every 50 ms;
// - DirectInput and WMI report one virtual Xbox 360 pad. The game builds
//   its XInput pad object only for a DirectInput game controller whose
//   WMI DeviceID has "IG_" (EnumDevices callback 0x797690, check
//   0x797AD0), so without this it never polls XInput. Only the exe's
//   import slots for DirectInput8Create, CoCreateInstance and
//   CoSetProxyBlanket are redirected; game code is unchanged;
// - GetForegroundWindow reports the game's window, because the game drops
//   pad input when it is not in front, and on the hidden desktop it never is;
// - ClipCursor and SetCursorPos do nothing (GetCursorPos returns a virtual
//   cursor that only SetCursorPos moves) and low-level keyboard/mouse hooks
//   are refused, so a run never clips, moves or watches the owner's input.
//
// Script lines, times in seconds since the DLL loaded, '#' starts a comment:
//   <t> <button> <hold s>          button: a b x y up down left right start back lb rb ls rs
//   <t> lstick <x> <y> <hold s>    x, y in -32768..32767
//   <t> peek <va> <len>            log <len> bytes at guest VA <va> (hex)
// Closed-loop queue lines start with '>' and run in file order, one after
// another, counted in polls of pad 0 instead of seconds (tools/retail/
// queue.md; the recomp runs the same lines through tools/retail/queue.luau):
//   > idle <polls>
//   > until <button> <va> <size> <op> <value> [hold 9] [gap 90] [max 60]
//   > wait <va> <size> <op> <value> [timeout polls 36000]
//   > peek <va> <len>   > peekp <va> <off> <len>   > mark <text>
// ffxii_pad.log gets the script, patches, DirectInput/WMI calls, the first
// poll, a poll count every 10 s, mutes and peeks.
#define COBJMACROS
#define CINTERFACE
#define DIRECTINPUT_VERSION 0x0800
#include <windows.h>
#include <initguid.h>
#include <audiopolicy.h>
#include <dinput.h>
#include <mmdeviceapi.h>
#include <oleauto.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

typedef struct {
  WORD wButtons;
  BYTE bLeftTrigger, bRightTrigger;
  SHORT sThumbLX, sThumbLY, sThumbRX, sThumbRY;
} Gamepad;
typedef struct {
  DWORD dwPacketNumber;
  Gamepad Gamepad;
} State;
typedef struct {
  WORD wLeftMotorSpeed, wRightMotorSpeed;
} Vibration;

typedef DWORD(WINAPI* GetStateFn)(DWORD, State*);
typedef DWORD(WINAPI* SetStateFn)(DWORD, Vibration*);

enum { kMaxEvents = 4096, kImageBase = 0x120000 };
typedef struct {
  double t, hold;
  WORD buttons;
  int stick, peek, done;
  SHORT x, y;
  ULONGLONG va;
  int len;
} Event;

static Event g_ev[kMaxEvents];
static int g_nev;
static int g_scripted;
static LARGE_INTEGER g_t0, g_freq;
static GetStateFn g_get;
static SetStateFn g_set;
static FILE* g_log;
static CRITICAL_SECTION g_log_cs;
static DWORD g_packet;
static LONG g_polls;
static double g_next_report = 10.0;

static const struct {
  const char* name;
  WORD bit;
} kButtons[] = {
    {"up", 0x0001},  {"down", 0x0002}, {"left", 0x0004},  {"right", 0x0008},
    {"start", 0x0010}, {"back", 0x0020}, {"ls", 0x0040},    {"rs", 0x0080},
    {"lb", 0x0100},  {"rb", 0x0200},   {"a", 0x1000},     {"b", 0x2000},
    {"x", 0x4000},   {"y", 0x8000},
};

static double Now(void) {
  LARGE_INTEGER t;
  QueryPerformanceCounter(&t);
  return (double)(t.QuadPart - g_t0.QuadPart) / (double)g_freq.QuadPart;
}

static void Log(const char* fmt, ...) {
  if (!g_log) return;
  EnterCriticalSection(&g_log_cs);
  fprintf(g_log, "%8.2f ", Now());
  va_list a;
  va_start(a, fmt);
  vfprintf(g_log, fmt, a);
  va_end(a);
  fputc('\n', g_log);
  fflush(g_log);
  LeaveCriticalSection(&g_log_cs);
}

// ---- Closed-loop queue (same grammar and log lines as queue.luau) ----------

enum { kMaxQueue = 1024, kRelease = 6 };
typedef struct {
  char op[8], cmp[4], text[64];
  WORD button;
  ULONGLONG va, value;
  long long a, b, c;  // until: hold, gap, max; wait: timeout; idle: polls
  int size, len, off;
} QItem;
static QItem g_q[kMaxQueue];
static int g_nq, g_qi;
static long long g_qpoll, g_qstart, g_qpress_at = -1;
static int g_qpresses;
static ULONGLONG g_qbase;  // value at the step's first poll, for "inc"
static int g_qbase_set;
static SHORT g_qlx, g_qly;  // left stick held by a "stick" step
static int g_qfailed;  // a multi-press until gave up or a wait/stick timed out, since the last check

static WORD ButtonBit(const char* name) {
  for (size_t i = 0; i < sizeof kButtons / sizeof kButtons[0]; i++)
    if (!_stricmp(name, kButtons[i].name)) return kButtons[i].bit;
  return 0;
}

static int ParseQueue(const char* line) {
  QItem q;
  memset(&q, 0, sizeof q);
  char btn[32];
  const char* l = line + 1;
  if (sscanf(l, " %7s", q.op) != 1 || g_nq >= kMaxQueue) return 0;
  const char* rest = strstr(l, q.op) + strlen(q.op);
  if (!strcmp(q.op, "idle")) {
    if (sscanf(rest, "%lld", &q.a) != 1) return 0;
  } else if (!strcmp(q.op, "until")) {
    q.a = 9, q.b = 90, q.c = 60;
    if (sscanf(rest, "%31s %llx %d %3s %lli %lld %lld %lld", btn, &q.va, &q.size, q.cmp, &q.value,
               &q.a, &q.b, &q.c) < 5)
      return 0;
    if (!(q.button = ButtonBit(btn))) return 0;
  } else if (!strcmp(q.op, "wait")) {
    q.a = 36000;
    if (sscanf(rest, "%llx %d %3s %lli %lld", &q.va, &q.size, q.cmp, &q.value, &q.a) < 4) return 0;
  } else if (!strcmp(q.op, "peek")) {
    if (sscanf(rest, "%llx %i", &q.va, &q.len) != 2) return 0;
  } else if (!strcmp(q.op, "peekp")) {
    if (sscanf(rest, "%llx %i %i", &q.va, &q.off, &q.len) != 3) return 0;
  } else if (!strcmp(q.op, "stick")) {
    // stick <lx> <ly> <polls> [<va> <size> <op> <value>]: with a condition,
    // the stick is held until it holds, for at most <polls>.
    const int n = sscanf(rest, "%i %i %lld %llx %d %3s %lli", &q.off, &q.len, &q.a, &q.va, &q.size,
                         q.cmp, &q.value);
    if (n != 3 && n != 7) return 0;
    q.c = n == 7;
  } else if (!strcmp(q.op, "check")) {
  } else if (!strcmp(q.op, "mark")) {
    while (*rest == ' ' || *rest == '\t') rest++;
    snprintf(q.text, sizeof q.text, "%s", rest);
    q.text[strcspn(q.text, "\r\n")] = 0;
  } else {
    return 0;
  }
  g_q[g_nq++] = q;
  return 1;
}

static int ReadGuest(ULONGLONG va, void* out, SIZE_T len) {
  const ULONGLONG at = (ULONGLONG)GetModuleHandleW(NULL) + va - kImageBase;
  SIZE_T got = 0;
  return ReadProcessMemory(GetCurrentProcess(), (void*)at, out, len, &got) && got == len;
}

static ULONGLONG ReadValue(ULONGLONG va, int size) {
  ULONGLONG v = 0;
  if (size < 1 || size > 8 || !ReadGuest(va, &v, (SIZE_T)size)) return ~0ull;
  return v;
}

static int Compare(ULONGLONG v, const char* cmp, ULONGLONG want) {
  if (!strcmp(cmp, "inc")) return v - g_qbase >= want && v - g_qbase < (1ull << 62);
  if (!strcmp(cmp, "eq")) return v == want;
  if (!strcmp(cmp, "ne")) return v != want;
  if (!strcmp(cmp, "ge")) return v >= want;
  if (!strcmp(cmp, "lt")) return v < want;
  return 0;
}

// Logs <len> bytes in 256-byte lines "peek <VA>: hex", the format both sides share.
static void PeekRange(ULONGLONG va, int len) {
  static unsigned char buf[256];
  static char hex[3 * 256 + 1];
  for (int done = 0; done < len; done += 256) {
    const int n = len - done < 256 ? len - done : 256;
    if (!ReadGuest(va + done, buf, (SIZE_T)n)) {
      Log("peek %llX: unreadable", va + done);
      continue;
    }
    for (int i = 0; i < n; i++) snprintf(hex + 3 * i, 4, "%02X ", buf[i]);
    Log("peek %llX: %s", va + done, hex);
  }
}

// Runs once per poll of pad 0; returns the buttons the queue holds down.
static WORD StepQueue(void) {
  g_qpoll++;
  while (g_qi < g_nq) {
    QItem* q = &g_q[g_qi];
    const long long in = g_qpoll - g_qstart;  // polls since this item started
    if (!g_qbase_set && (!strcmp(q->op, "until") || !strcmp(q->op, "wait") ||
                         (!strcmp(q->op, "stick") && q->c))) {
      g_qbase = ReadValue(q->va, q->size);  // "inc" counts from here
      g_qbase_set = 1;
    }
    if (!strcmp(q->op, "idle")) {
      if (in < q->a) return 0;
    } else if (!strcmp(q->op, "wait")) {
      const ULONGLONG v = ReadValue(q->va, q->size);
      if (Compare(v, q->cmp, q->value)) {
        Log("q %d poll %lld: wait %llX met after %lld polls, value %llu", g_qi, g_qpoll, q->va,
            in, v);
      } else if (in >= q->a) {
        Log("q %d poll %lld: wait %llX timed out, value %llu", g_qi, g_qpoll, q->va, v);
        g_qfailed = 1;
      } else {
        return 0;
      }
    } else if (!strcmp(q->op, "until")) {
      const ULONGLONG v = ReadValue(q->va, q->size);
      const int pressing = g_qpress_at >= 0 && g_qpoll - g_qpress_at < q->a;
      if (!pressing && Compare(v, q->cmp, q->value)) {
        Log("q %d poll %lld: until %llX met after %d presses, value %llu", g_qi, g_qpoll, q->va,
            g_qpresses, v);
        g_qpress_at = -1, g_qpresses = 0;
      } else if (!pressing && g_qpresses >= q->c &&
                 g_qpoll - g_qpress_at >= q->a + q->b) {
        Log("q %d poll %lld: until %llX gave up after %d presses, value %llu", g_qi, g_qpoll,
            q->va, g_qpresses, v);
        if (q->c > 1) g_qfailed = 1;
        g_qpress_at = -1, g_qpresses = 0;
      } else {
        // A step's first press waits kRelease polls, so it never merges with
        // the previous step's press; later presses wait hold + gap.
        if (!pressing && (g_qpress_at < 0 ? in >= kRelease : g_qpoll - g_qpress_at >= q->a + q->b)) {
          g_qpress_at = g_qpoll;
          g_qpresses++;
          Log("q %d poll %lld: press %d, value %llu", g_qi, g_qpoll, g_qpresses, v);
        }
        return g_qpress_at >= 0 && g_qpoll - g_qpress_at < q->a ? q->button : 0;
      }
    } else if (!strcmp(q->op, "peek")) {
      PeekRange(q->va, q->len);
    } else if (!strcmp(q->op, "peekp")) {
      ULONGLONG p = 0;
      if (ReadGuest(q->va, &p, 8) && p) {
        Log("peekp %llX -> %llX", q->va, p);
        PeekRange(p + (ULONGLONG)q->off, q->len);
      } else {
        Log("peekp %llX: null", q->va);
      }
    } else if (!strcmp(q->op, "stick")) {
      if (in == 0) Log("q %d poll %lld: stick %d %d for %lld polls", g_qi, g_qpoll, q->off, q->len, q->a);
      int hold = in < q->a;
      if (q->c) {
        const ULONGLONG v = ReadValue(q->va, q->size);
        if (Compare(v, q->cmp, q->value)) {
          Log("q %d poll %lld: stick %llX met after %lld polls, value %llu", g_qi, g_qpoll, q->va, in, v);
          hold = 0;
        } else if (!hold) {
          Log("q %d poll %lld: stick %llX timed out, value %llu", g_qi, g_qpoll, q->va, v);
          g_qfailed = 1;
        }
      }
      if (hold) {
        g_qlx = (SHORT)q->off, g_qly = (SHORT)q->len;
        return 0;
      }
      g_qlx = g_qly = 0;
    } else if (!strcmp(q->op, "check")) {
      // stops the queue if a step since the last check failed, so later
      // presses never act on a screen the script did not reach
      if (g_qfailed) {
        Log("q %d poll %lld: check failed, queue stopped", g_qi, g_qpoll);
        g_qi = g_nq;
        Log("q done at poll %lld", g_qpoll);
        return 0;
      }
      Log("q %d poll %lld: check passed", g_qi, g_qpoll);
    } else if (!strcmp(q->op, "mark")) {
      Log("q %d poll %lld: mark %s", g_qi, g_qpoll, q->text);
    }
    g_qbase_set = 0;
    g_qi++;
    g_qstart = g_qpoll;
    if (g_qi == g_nq) Log("q done at poll %lld", g_qpoll);
  }
  return 0;
}

static void DirOf(HMODULE m, char* out, size_t n) {
  GetModuleFileNameA(m, out, (DWORD)n);
  char* s = strrchr(out, '\\');
  if (s) s[1] = 0;
}

static void LoadScript(HMODULE self) {
  char dir[MAX_PATH], path[MAX_PATH];
  DirOf(self, dir, sizeof dir);
  snprintf(path, sizeof path, "%sffxii_pad.txt", dir);
  FILE* f = fopen(path, "r");
  if (!f) return;
  snprintf(path, sizeof path, "%sffxii_pad.log", dir);
  InitializeCriticalSection(&g_log_cs);
  g_log = fopen(path, "w");
  g_scripted = 1;
  char line[256];
  while (fgets(line, sizeof line, f) && g_nev < kMaxEvents) {
    char* h = strchr(line, '#');
    if (h) *h = 0;
    const char* first = line + strspn(line, " \t");
    if (*first == '>') {
      if (!ParseQueue(first)) Log("bad queue line: %s", first);
      continue;
    }
    Event e = {0};
    char name[32];
    int x, y;
    if (sscanf(line, "%lf lstick %d %d %lf", &e.t, &x, &y, &e.hold) == 4) {
      e.stick = 1;
      e.x = (SHORT)x;
      e.y = (SHORT)y;
    } else if (sscanf(line, "%lf peek %llx %d", &e.t, &e.va, &e.len) == 3) {
      e.peek = 1;
      if (e.len < 1 || e.len > 256) continue;
    } else if (sscanf(line, "%lf %31s %lf", &e.t, name, &e.hold) == 3) {
      for (size_t i = 0; i < sizeof kButtons / sizeof kButtons[0]; i++)
        if (!_stricmp(name, kButtons[i].name)) e.buttons = kButtons[i].bit;
      if (!e.buttons) {
        Log("unknown button: %s", name);
        continue;
      }
    } else {
      continue;
    }
    g_ev[g_nev++] = e;
  }
  fclose(f);
  Log("script: %d events, %d queue items", g_nev, g_nq);
}

static void LoadSystem(void) {
  char sys[MAX_PATH], path[MAX_PATH];
  GetSystemDirectoryA(sys, sizeof sys);
  snprintf(path, sizeof path, "%s\\xinput1_4.dll", sys);
  HMODULE m = LoadLibraryA(path);
  if (!m) {
    snprintf(path, sizeof path, "%s\\xinput9_1_0.dll", sys);
    m = LoadLibraryA(path);
  }
  if (m) {
    g_get = (GetStateFn)(void*)GetProcAddress(m, "XInputGetState");
    g_set = (SetStateFn)(void*)GetProcAddress(m, "XInputSetState");
  }
}

// ---- Mute and peeks (monitor thread) ----------------------------------------

DEFINE_GUID(kCLSID_MMDeviceEnumerator, 0xBCDE0395, 0xE52F, 0x467C, 0x8E, 0x3D, 0xC4, 0x57, 0x92,
            0x91, 0x69, 0x2E);
DEFINE_GUID(kIID_IMMDeviceEnumerator, 0xA95664D2, 0x9614, 0x4F35, 0xA7, 0x46, 0xDE, 0x8D, 0xB6,
            0x36, 0x17, 0xE6);
DEFINE_GUID(kIID_IAudioSessionManager2, 0x77AA99A0, 0x1BD6, 0x484F, 0x8B, 0xC7, 0x2C, 0x65, 0x4C,
            0x9A, 0x9B, 0x6F);
DEFINE_GUID(kIID_IAudioSessionControl2, 0xBFB7FF88, 0x7239, 0x4FC9, 0x8F, 0xA2, 0x07, 0xC9, 0x50,
            0xBE, 0x9C, 0x6D);
DEFINE_GUID(kIID_ISimpleAudioVolume, 0x87CE5498, 0x68D6, 0x44E5, 0x92, 0x15, 0x6D, 0xA4, 0x7E,
            0xF8, 0x83, 0xD8);

static int MuteOwnSessions(IMMDeviceEnumerator* en) {
  int muted = 0;
  const DWORD pid = GetCurrentProcessId();
  IMMDeviceCollection* devs = NULL;
  if (FAILED(IMMDeviceEnumerator_EnumAudioEndpoints(en, eRender, DEVICE_STATE_ACTIVE, &devs)))
    return 0;
  UINT nd = 0;
  IMMDeviceCollection_GetCount(devs, &nd);
  for (UINT d = 0; d < nd; d++) {
    IMMDevice* dev = NULL;
    if (FAILED(IMMDeviceCollection_Item(devs, d, &dev))) continue;
    IAudioSessionManager2* mgr = NULL;
    if (SUCCEEDED(IMMDevice_Activate(dev, &kIID_IAudioSessionManager2, CLSCTX_ALL, NULL,
                                     (void**)&mgr))) {
      IAudioSessionEnumerator* se = NULL;
      if (SUCCEEDED(IAudioSessionManager2_GetSessionEnumerator(mgr, &se))) {
        int ns = 0;
        IAudioSessionEnumerator_GetCount(se, &ns);
        for (int i = 0; i < ns; i++) {
          IAudioSessionControl* s = NULL;
          if (FAILED(IAudioSessionEnumerator_GetSession(se, i, &s))) continue;
          IAudioSessionControl2* s2 = NULL;
          DWORD spid = 0;
          if (SUCCEEDED(IAudioSessionControl_QueryInterface(s, &kIID_IAudioSessionControl2,
                                                            (void**)&s2))) {
            IAudioSessionControl2_GetProcessId(s2, &spid);
            IAudioSessionControl2_Release(s2);
          }
          if (spid == pid) {
            ISimpleAudioVolume* v = NULL;
            if (SUCCEEDED(IAudioSessionControl_QueryInterface(s, &kIID_ISimpleAudioVolume,
                                                              (void**)&v))) {
              BOOL m = FALSE;
              ISimpleAudioVolume_GetMute(v, &m);
              if (!m) {
                ISimpleAudioVolume_SetMute(v, TRUE, NULL);
                muted++;
              }
              ISimpleAudioVolume_Release(v);
            }
          }
          IAudioSessionControl_Release(s);
        }
        IAudioSessionEnumerator_Release(se);
      }
      IAudioSessionManager2_Release(mgr);
    }
    IMMDevice_Release(dev);
  }
  IMMDeviceCollection_Release(devs);
  return muted;
}

static void DoPeek(Event* e) {
  unsigned char buf[256];
  const ULONGLONG base = (ULONGLONG)GetModuleHandleW(NULL);
  const ULONGLONG at = base + e->va - kImageBase;
  SIZE_T got = 0;
  if (!ReadProcessMemory(GetCurrentProcess(), (void*)at, buf, (SIZE_T)e->len, &got) ||
      got != (SIZE_T)e->len) {
    Log("peek %llX: unreadable", e->va);
    return;
  }
  char hex[3 * 256 + 1];
  for (int i = 0; i < e->len; i++) snprintf(hex + 3 * i, 4, "%02X ", buf[i]);
  Log("peek %llX: %s", e->va, hex);
}

static DWORD WINAPI Monitor(void* unused) {
  (void)unused;
  CoInitializeEx(NULL, COINIT_MULTITHREADED);
  IMMDeviceEnumerator* en = NULL;
  HRESULT hr = CoCreateInstance(&kCLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL,
                                &kIID_IMMDeviceEnumerator, (void**)&en);
  Log("mute: device enumerator %s (hr %08lX)", SUCCEEDED(hr) ? "ok" : "FAILED", hr);
  for (;;) {
    if (en) {
      int n = MuteOwnSessions(en);
      if (n) Log("mute: muted %d session(s)", n);
    }
    const double t = Now();
    for (int i = 0; i < g_nev; i++)
      if (g_ev[i].peek && !g_ev[i].done && t >= g_ev[i].t) {
        g_ev[i].done = 1;
        DoPeek(&g_ev[i]);
      }
    Sleep(50);
  }
}

// ---- Import slot redirection -------------------------------------------------

static void** FindImportSlot(const char* dll, const char* fn) {
  unsigned char* base = (unsigned char*)GetModuleHandleW(NULL);
  IMAGE_NT_HEADERS64* nt = (IMAGE_NT_HEADERS64*)(base + ((IMAGE_DOS_HEADER*)base)->e_lfanew);
  IMAGE_DATA_DIRECTORY dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
  if (!dir.VirtualAddress) return NULL;
  for (IMAGE_IMPORT_DESCRIPTOR* d = (IMAGE_IMPORT_DESCRIPTOR*)(base + dir.VirtualAddress);
       d->Name; d++) {
    if (_stricmp((const char*)(base + d->Name), dll)) continue;
    IMAGE_THUNK_DATA64* names = (IMAGE_THUNK_DATA64*)(base + d->OriginalFirstThunk);
    IMAGE_THUNK_DATA64* slots = (IMAGE_THUNK_DATA64*)(base + d->FirstThunk);
    for (; names->u1.AddressOfData; names++, slots++) {
      if (IMAGE_SNAP_BY_ORDINAL64(names->u1.Ordinal)) continue;
      IMAGE_IMPORT_BY_NAME* ibn = (IMAGE_IMPORT_BY_NAME*)(base + names->u1.AddressOfData);
      if (!strcmp((const char*)ibn->Name, fn)) return (void**)&slots->u1.Function;
    }
  }
  return NULL;
}

static void* Redirect(const char* dll, const char* fn, void* repl) {
  void** slot = FindImportSlot(dll, fn);
  if (!slot) {
    Log("patch %s!%s: no import slot", dll, fn);
    return NULL;
  }
  void* old = *slot;
  DWORD prot;
  VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &prot);
  *slot = repl;
  VirtualProtect(slot, sizeof *slot, prot, &prot);
  Log("patch %s!%s: slot %p redirected", dll, fn, (void*)slot);
  return old;
}

// ---- DirectInput: one extra game controller ----------------------------------

typedef HRESULT(WINAPI* DI8CreateFn)(HINSTANCE, DWORD, REFIID, LPVOID*, LPUNKNOWN);
typedef HRESULT(STDMETHODCALLTYPE* EnumDevicesAFn)(IDirectInput8A*, DWORD,
                                                   LPDIENUMDEVICESCALLBACKA, LPVOID, DWORD);
static DI8CreateFn g_di8_create;
static EnumDevicesAFn g_enum_devices;
static LPDIENUMDEVICESCALLBACKA g_user_cb;
static BOOL g_user_cb_result;

// The product GUID DirectInput gives an Xbox 360 pad: VID 045E, PID 028E.
static const GUID kPadProduct = {0x028E045E, 0, 0, {0, 0, 'P', 'I', 'D', 'V', 'I', 'D'}};
static const GUID kPadInstance = {0x9A6F1D20, 0xD5A0, 0x11CF,
                                  {'X', 'I', 'N', 'P', 'U', 'T', 0, 0}};

static BOOL CALLBACK PassCallback(LPCDIDEVICEINSTANCEA di, LPVOID ref) {
  Log("dinput: device type %08lX product %08lX", di->dwDevType, di->guidProduct.Data1);
  g_user_cb_result = g_user_cb(di, ref);
  return g_user_cb_result;
}

// The game uses IDirectInput8A (its EnumDevices callback 0x797690 copies a
// 0x244-byte DIDEVICEINSTANCEA).
static HRESULT STDMETHODCALLTYPE EnumDevicesA(IDirectInput8A* self, DWORD type,
                                              LPDIENUMDEVICESCALLBACKA cb, LPVOID ref,
                                              DWORD flags) {
  g_user_cb = cb;
  g_user_cb_result = DIENUM_CONTINUE;
  HRESULT hr = g_enum_devices(self, type, PassCallback, ref, flags);
  const DWORD cls = type & 0xFF;
  const int pads = cls == DI8DEVCLASS_ALL || cls == DI8DEVCLASS_GAMECTRL ||
                   cls == DI8DEVTYPE_GAMEPAD;
  Log("dinput: EnumDevices(type %lX, flags %lX) -> %08lX; virtual pad %s", type, flags, hr,
      pads && g_user_cb_result != DIENUM_STOP ? "added" : "not added");
  if (SUCCEEDED(hr) && pads && g_user_cb_result != DIENUM_STOP) {
    DIDEVICEINSTANCEA di;
    memset(&di, 0, sizeof di);
    di.dwSize = sizeof di;
    di.guidInstance = kPadInstance;
    di.guidProduct = kPadProduct;
    di.dwDevType = DI8DEVTYPE_GAMEPAD | (DI8DEVTYPEGAMEPAD_STANDARD << 8) | DIDEVTYPE_HID;
    strcpy(di.tszInstanceName, "Controller (XBOX 360 For Windows)");
    strcpy(di.tszProductName, "Controller (XBOX 360 For Windows)");
    di.wUsagePage = 1;
    di.wUsage = 5;
    BOOL r = cb(&di, ref);
    Log("dinput: virtual pad callback -> %d", r);
  }
  return hr;
}

static HRESULT WINAPI MyDirectInput8Create(HINSTANCE h, DWORD ver, REFIID riid, LPVOID* out,
                                           LPUNKNOWN outer) {
  HRESULT hr = g_di8_create(h, ver, riid, out, outer);
  const int ansi = IsEqualGUID(riid, &IID_IDirectInput8A);
  Log("dinput: DirectInput8Create(version %lX, %s) -> %08lX", ver, ansi ? "A" : "not A", hr);
  if (SUCCEEDED(hr) && ansi && *out && !g_enum_devices) {
    void** vt = *(void***)*out;  // slot 4: EnumDevices
    g_enum_devices = (EnumDevicesAFn)vt[4];
    DWORD prot;
    VirtualProtect(&vt[4], sizeof vt[4], PAGE_READWRITE, &prot);
    vt[4] = (void*)EnumDevicesA;
    VirtualProtect(&vt[4], sizeof vt[4], prot, &prot);
  }
  return hr;
}

// ---- WMI: Win32_PNPEntity lists the virtual pad --------------------------------
// Minimal objects for the DirectX SDK's IsXInputDevice: IWbemLocator::
// ConnectServer, IWbemServices::CreateInstanceEnum, IEnumWbemClassObject::
// Next and IWbemClassObject::Get("DeviceID"). Every other method fails.

DEFINE_GUID(kCLSID_WbemLocator, 0x4590F811, 0x1D3A, 0x11D0, 0x89, 0x1F, 0x00, 0xAA, 0x00, 0x4B,
            0x2E, 0x24);

typedef struct {
  void** vt;
} FakeObj;

static HRESULT STDMETHODCALLTYPE Fake_QI(FakeObj* self, REFIID iid, void** out) {
  (void)iid;
  *out = self;  // the SDK code asks only for the interface it already has
  return S_OK;
}
static ULONG STDMETHODCALLTYPE Fake_AddRef(FakeObj* self) {
  (void)self;
  return 1;
}
static ULONG STDMETHODCALLTYPE Fake_Release(FakeObj* self) {
  (void)self;
  return 1;
}
static HRESULT STDMETHODCALLTYPE Fake_NotImpl(void) { return E_NOTIMPL; }

static void* g_locator_vt[3 + 1];
static void* g_services_vt[3 + 23];
static void* g_enum_vt[3 + 5];
static void* g_object_vt[3 + 24];
static FakeObj g_locator = {g_locator_vt}, g_services = {g_services_vt}, g_enum = {g_enum_vt},
               g_object = {g_object_vt};
static int g_enum_left;

static int IsFake(void* p) {
  return p == &g_locator || p == &g_services || p == &g_enum || p == &g_object;
}

static HRESULT STDMETHODCALLTYPE Loc_ConnectServer(FakeObj* self, BSTR ns, BSTR user, BSTR pw,
                                                   BSTR locale, long flags, BSTR auth,
                                                   void* ctx, void** out) {
  (void)self, (void)user, (void)pw, (void)locale, (void)flags, (void)auth, (void)ctx;
  Log("wmi: ConnectServer(%ls)", ns ? ns : L"");
  *out = &g_services;
  return S_OK;
}

static HRESULT STDMETHODCALLTYPE Svc_CreateInstanceEnum(FakeObj* self, BSTR cls, long flags,
                                                        void* ctx, void** out) {
  (void)self, (void)flags, (void)ctx;
  Log("wmi: CreateInstanceEnum(%ls)", cls ? cls : L"");
  g_enum_left = 1;
  *out = &g_enum;
  return S_OK;
}

static HRESULT STDMETHODCALLTYPE Enum_Next(FakeObj* self, long timeout, ULONG count,
                                           void** objs, ULONG* returned) {
  (void)self, (void)timeout;
  ULONG n = 0;
  if (count && g_enum_left) {
    g_enum_left = 0;
    objs[n++] = &g_object;
  }
  *returned = n;
  return n == count ? S_OK : 1;  // WBEM_S_FALSE
}

static HRESULT STDMETHODCALLTYPE Obj_Get(FakeObj* self, LPCWSTR name, long flags, VARIANT* v,
                                         long* type, long* flavor) {
  (void)self, (void)flags;
  if (type) *type = 0;
  if (flavor) *flavor = 0;
  if (!name || _wcsicmp(name, L"DeviceID")) return 0x80041002;  // WBEM_E_NOT_FOUND
  VariantInit(v);
  v->vt = VT_BSTR;
  v->bstrVal = SysAllocString(L"HID\\VID_045E&PID_028E&IG_00\\8&1&0&0000");
  return S_OK;
}

static void InitWmi(void) {
  void** tables[] = {g_locator_vt, g_services_vt, g_enum_vt, g_object_vt};
  const size_t sizes[] = {sizeof g_locator_vt, sizeof g_services_vt, sizeof g_enum_vt,
                          sizeof g_object_vt};
  for (int t = 0; t < 4; t++) {
    for (size_t i = 0; i < sizes[t] / sizeof(void*); i++) tables[t][i] = (void*)Fake_NotImpl;
    tables[t][0] = (void*)Fake_QI;
    tables[t][1] = (void*)Fake_AddRef;
    tables[t][2] = (void*)Fake_Release;
  }
  g_locator_vt[3] = (void*)Loc_ConnectServer;
  g_services_vt[18] = (void*)Svc_CreateInstanceEnum;
  g_enum_vt[4] = (void*)Enum_Next;
  g_object_vt[4] = (void*)Obj_Get;
}

typedef HRESULT(WINAPI* CoCreateFn)(REFCLSID, LPUNKNOWN, DWORD, REFIID, LPVOID*);
typedef HRESULT(WINAPI* BlanketFn)(IUnknown*, DWORD, DWORD, OLECHAR*, DWORD, DWORD, void*,
                                   DWORD);
static CoCreateFn g_cocreate;
static BlanketFn g_blanket;

static HRESULT WINAPI MyCoCreateInstance(REFCLSID clsid, LPUNKNOWN outer, DWORD ctx, REFIID iid,
                                         LPVOID* out) {
  if (IsEqualGUID(clsid, &kCLSID_WbemLocator)) {
    Log("wmi: CoCreateInstance(WbemLocator) -> virtual locator");
    *out = &g_locator;
    return S_OK;
  }
  return g_cocreate(clsid, outer, ctx, iid, out);
}

static HRESULT WINAPI MyCoSetProxyBlanket(IUnknown* p, DWORD a, DWORD b, OLECHAR* c, DWORD d,
                                          DWORD e, void* f, DWORD g) {
  if (IsFake(p)) return S_OK;
  return g_blanket(p, a, b, c, d, e, f, g);
}

// ---- Focus: the game drops pad input unless it is the foreground window ------
// (0x7A2229 compares GetForegroundWindow with its window at 0x2EA5248). On
// the hidden desktop it never is, so when the real foreground window
// belongs to another process, answer with this process's top-level window.

typedef HWND(WINAPI* ForegroundFn)(void);
static ForegroundFn g_foreground;
static HWND g_own_window;

static BOOL CALLBACK FindOwnWindow(HWND h, LPARAM unused) {
  (void)unused;
  DWORD pid = 0;
  GetWindowThreadProcessId(h, &pid);
  if (pid != GetCurrentProcessId() || GetWindow(h, GW_OWNER) || !IsWindowVisible(h)) return TRUE;
  g_own_window = h;
  return FALSE;
}

static HWND WINAPI MyGetForegroundWindow(void) {
  HWND h = g_foreground();
  DWORD pid = 0;
  if (h) GetWindowThreadProcessId(h, &pid);
  if (pid == GetCurrentProcessId()) return h;
  if (!g_own_window || !IsWindow(g_own_window)) {
    g_own_window = NULL;
    EnumWindows(FindOwnWindow, 0);
    if (g_own_window) Log("focus: reporting window %p as foreground", (void*)g_own_window);
  }
  return g_own_window ? g_own_window : h;
}

// ---- Owner's mouse and keyboard: never clipped, moved or hooked -------------
// A retail run on the hidden desktop clipped the owner's cursor to the game's
// window size (2026-12-03), so in compare runs the exe's ClipCursor and
// SetCursorPos succeed without doing anything, and low-level keyboard and
// mouse hooks (global, they would see the owner's input) get a dummy handle.

typedef HHOOK(WINAPI* SetHookFn)(int, HOOKPROC, HINSTANCE, DWORD);
typedef BOOL(WINAPI* UnhookFn)(HHOOK);
static SetHookFn g_set_hook;
static UnhookFn g_unhook;
static HHOOK const kDummyHook = (HHOOK)(LONG_PTR)0x7E57;
static LONG g_clips, g_moves;

static BOOL WINAPI MyClipCursor(const RECT* r) {
  if (InterlockedIncrement(&g_clips) <= 5)
    Log("cursor: ClipCursor(%s) blocked", r ? "rect" : "NULL");
  return TRUE;
}

// The game recentres the cursor (0x7A0410, SetCursorPos) and turns the camera
// by GetCursorPos minus the last position (0x7A247F). With SetCursorPos
// blocked, the real cursor's offset from the centre became a mouse delta and
// the field camera kept turning (retail run r3), so the stick, which is camera
// relative, walked the party the wrong way. The game therefore sees a virtual
// cursor: frozen at the first real reading, moved only by its own SetCursorPos.
static CRITICAL_SECTION g_cursor_lock;
static POINT g_cursor;
static int g_cursor_set;
typedef BOOL(WINAPI* GetCursorPosFn)(LPPOINT);
static GetCursorPosFn g_get_cursor;

static BOOL WINAPI MySetCursorPos(int x, int y) {
  if (InterlockedIncrement(&g_moves) <= 5) Log("cursor: SetCursorPos(%d, %d) blocked", x, y);
  EnterCriticalSection(&g_cursor_lock);
  g_cursor.x = x; g_cursor.y = y; g_cursor_set = 1;
  LeaveCriticalSection(&g_cursor_lock);
  return TRUE;
}

static BOOL WINAPI MyGetCursorPos(LPPOINT p) {
  if (!p) return FALSE;
  EnterCriticalSection(&g_cursor_lock);
  if (!g_cursor_set) {
    POINT r = {0, 0};
    if (g_get_cursor) g_get_cursor(&r);
    g_cursor = r; g_cursor_set = 1;
    Log("cursor: GetCursorPos frozen at (%ld, %ld)", r.x, r.y);
  }
  *p = g_cursor;
  LeaveCriticalSection(&g_cursor_lock);
  return TRUE;
}

static HHOOK WINAPI MySetWindowsHookExW(int id, HOOKPROC fn, HINSTANCE mod, DWORD thread) {
  if (id == WH_KEYBOARD_LL || id == WH_MOUSE_LL) {
    Log("hook: SetWindowsHookExW(%d) blocked", id);
    return kDummyHook;
  }
  Log("hook: SetWindowsHookExW(%d, thread %lu) passed on", id, thread);
  return g_set_hook(id, fn, mod, thread);
}

static BOOL WINAPI MyUnhookWindowsHookEx(HHOOK h) {
  return h == kDummyHook ? TRUE : g_unhook(h);
}

static void PatchImports(void) {
  InitWmi();
  g_di8_create = (DI8CreateFn)Redirect("dinput8.dll", "DirectInput8Create",
                                       (void*)MyDirectInput8Create);
  g_cocreate = (CoCreateFn)Redirect("ole32.dll", "CoCreateInstance", (void*)MyCoCreateInstance);
  g_blanket = (BlanketFn)Redirect("ole32.dll", "CoSetProxyBlanket", (void*)MyCoSetProxyBlanket);
  g_foreground =
      (ForegroundFn)Redirect("user32.dll", "GetForegroundWindow", (void*)MyGetForegroundWindow);
  Redirect("user32.dll", "ClipCursor", (void*)MyClipCursor);
  InitializeCriticalSection(&g_cursor_lock);
  Redirect("user32.dll", "SetCursorPos", (void*)MySetCursorPos);
  g_get_cursor = (GetCursorPosFn)Redirect("user32.dll", "GetCursorPos", (void*)MyGetCursorPos);
  g_set_hook = (SetHookFn)Redirect("user32.dll", "SetWindowsHookExW", (void*)MySetWindowsHookExW);
  g_unhook = (UnhookFn)Redirect("user32.dll", "UnhookWindowsHookEx", (void*)MyUnhookWindowsHookEx);
}

// ---- Entry points -------------------------------------------------------------

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID unused) {
  (void)unused;
  if (reason == DLL_PROCESS_ATTACH) {
    QueryPerformanceFrequency(&g_freq);
    QueryPerformanceCounter(&g_t0);
    LoadScript(self);
    if (g_scripted) {
      PatchImports();
      HANDLE th = CreateThread(NULL, 0, Monitor, NULL, 0, NULL);
      if (th) CloseHandle(th);
    }
  }
  return TRUE;
}

__declspec(dllexport) DWORD WINAPI XInputGetState(DWORD user, State* st) {
  if (!g_scripted) {
    if (!g_get) LoadSystem();
    return g_get ? g_get(user, st) : ERROR_DEVICE_NOT_CONNECTED;
  }
  if (user != 0 || !st) return ERROR_DEVICE_NOT_CONNECTED;
  const double t = Now();
  const LONG n = InterlockedIncrement(&g_polls);
  if (n == 1) Log("xinput: first poll");
  if (t >= g_next_report) {
    Log("xinput: %ld polls", n);
    g_next_report += 10.0;
  }
  Gamepad p = {0};
  p.wButtons = StepQueue();
  p.sThumbLX = g_qlx;
  p.sThumbLY = g_qly;
  for (int i = 0; i < g_nev; i++) {
    const Event* e = &g_ev[i];
    if (e->peek || t < e->t || t >= e->t + e->hold) continue;
    p.wButtons |= e->buttons;
    if (e->stick) {
      p.sThumbLX = e->x;
      p.sThumbLY = e->y;
    }
  }
  static Gamepad last;
  if (memcmp(&p, &last, sizeof p)) {
    g_packet++;
    last = p;
    Log("xinput: buttons %04X", p.wButtons);
  }
  st->dwPacketNumber = g_packet;
  st->Gamepad = p;
  return ERROR_SUCCESS;
}

__declspec(dllexport) DWORD WINAPI XInputSetState(DWORD user, Vibration* v) {
  if (!g_scripted) {
    if (!g_get) LoadSystem();
    return g_set ? g_set(user, v) : ERROR_DEVICE_NOT_CONNECTED;
  }
  return user == 0 ? ERROR_SUCCESS : ERROR_DEVICE_NOT_CONNECTED;
}
