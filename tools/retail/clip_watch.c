// Cursor-clip watchdog for retail compare runs. Polls GetClipCursor every
// 250 ms and compares it with the whole virtual screen. If the cursor is ever
// confined while the game runs, it kills the game by the PID in <pidfile>,
// releases the clip (ClipCursor(NULL)) and logs it. It catches clips the XInput
// proxy cannot see (GetProcAddress, DirectInput exclusive mode, overlays).
// Usage: clip_watch.exe <pidfile> <log> [max secs, default 900]
// Exit 0: game exited or stop file (<pidfile>.stop) seen, never clipped;
//      2: a clip was seen (game killed); 3: clipped before the game started.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static FILE* g_log;
static DWORD g_t0;

static void Log(const char* fmt, ...) {
  va_list a;
  va_start(a, fmt);
  fprintf(g_log, "%7.2f ", (GetTickCount() - g_t0) / 1000.0);
  vfprintf(g_log, fmt, a);
  fputc('\n', g_log);
  fflush(g_log);
  va_end(a);
}

static RECT Virtual(void) {
  RECT r;
  r.left = GetSystemMetrics(SM_XVIRTUALSCREEN);
  r.top = GetSystemMetrics(SM_YVIRTUALSCREEN);
  r.right = r.left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
  r.bottom = r.top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
  return r;
}

static DWORD ReadPid(const char* path) {
  FILE* f = fopen(path, "r");
  if (!f) return 0;
  char b[32] = {0};
  fread(b, 1, sizeof b - 1, f);
  fclose(f);
  return (DWORD)strtoul(b, NULL, 10);
}

int main(int argc, char** argv) {
  if (argc < 3) return 1;
  g_t0 = GetTickCount();
  g_log = fopen(argv[2], "a");
  if (!g_log) return 1;
  const double max_s = argc > 3 ? atof(argv[3]) : 900;
  char stop[MAX_PATH];
  snprintf(stop, sizeof stop, "%s.stop", argv[1]);
  DWORD pid = 0;
  HANDLE game = NULL;
  long polls = 0;
  RECT v = Virtual(), c;
  GetClipCursor(&c);
  Log("start: virtual screen %ld,%ld-%ld,%ld, clip %ld,%ld-%ld,%ld", v.left, v.top, v.right,
      v.bottom, c.left, c.top, c.right, c.bottom);
  if (!EqualRect(&c, &v)) {
    Log("ALREADY CLIPPED before the game started; not starting the watch");
    return 3;
  }
  for (;;) {
    if ((GetTickCount() - g_t0) / 1000.0 > max_s) {
      Log("max time reached after %ld polls, never clipped", polls);
      return 0;
    }
    if (GetFileAttributesA(stop) != INVALID_FILE_ATTRIBUTES) {
      Log("stop file after %ld polls, never clipped", polls);
      return 0;
    }
    if (!pid && (pid = ReadPid(argv[1])) != 0) {
      game = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE,
                         pid);
      Log("game pid %lu (%s)", pid, game ? "opened" : "open FAILED");
    }
    if (game && WaitForSingleObject(game, 0) == WAIT_OBJECT_0) {
      Log("game exited after %ld polls, never clipped", polls);
      return 0;
    }
    v = Virtual();
    GetClipCursor(&c);
    polls++;
    if (!EqualRect(&c, &v)) {
      Log("CLIPPED to %ld,%ld-%ld,%ld (virtual %ld,%ld-%ld,%ld) at poll %ld", c.left, c.top,
          c.right, c.bottom, v.left, v.top, v.right, v.bottom, polls);
      if (game) Log("kill pid %lu: %s", pid, TerminateProcess(game, 1) ? "ok" : "FAILED");
      else Log("no game pid yet; nothing killed");
      ClipCursor(NULL);
      GetClipCursor(&c);
      Log("after release: clip %ld,%ld-%ld,%ld", c.left, c.top, c.right, c.bottom);
      return 2;
    }
    Sleep(250);
  }
}
