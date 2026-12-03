// Checks that the XInput proxy (with ffxii_pad.txt present) redirects this
// exe's ClipCursor, SetCursorPos, SetWindowsHookExW and UnhookWindowsHookEx
// import slots into itself, and only then calls them: the real clip rect and
// cursor must not change. Build next to XINPUT9_1_0.dll with a one-line
// ffxii_pad.txt ('> idle 1'):  clang -O1 -o input_block_test.exe input_block_test.c -luser32
#include <windows.h>
#include <stdio.h>
extern void* __imp_ClipCursor; extern void* __imp_SetCursorPos;
extern void* __imp_SetWindowsHookExW; extern void* __imp_UnhookWindowsHookEx;
static int Inside(void* p, HMODULE m) {
  MEMORY_BASIC_INFORMATION mi; return VirtualQuery(p, &mi, sizeof mi) && mi.AllocationBase == (void*)m;
}
int main(void) {
  void* before[4] = {__imp_ClipCursor, __imp_SetCursorPos, __imp_SetWindowsHookExW, __imp_UnhookWindowsHookEx};
  HMODULE m = LoadLibraryA("XINPUT9_1_0.dll");
  void* after[4] = {__imp_ClipCursor, __imp_SetCursorPos, __imp_SetWindowsHookExW, __imp_UnhookWindowsHookEx};
  const char* n[4] = {"ClipCursor", "SetCursorPos", "SetWindowsHookExW", "UnhookWindowsHookEx"};
  int ok = 1;
  for (int i = 0; i < 4; i++) {
    int in = Inside(after[i], m);
    printf("%-20s slot %p -> %p, in proxy: %s\n", n[i], before[i], after[i], in ? "yes" : "NO");
    ok &= in;
  }
  if (!ok) { puts("FAIL: not redirected; nothing called"); return 1; }
  RECT c0, c1, r = {0, 0, 10, 10}; POINT p0, p1;
  GetClipCursor(&c0); GetCursorPos(&p0);
  BOOL a = ((BOOL(WINAPI*)(const RECT*))after[0])(&r);
  BOOL b = ((BOOL(WINAPI*)(int, int))after[1])(1, 1);
  HHOOK h = ((HHOOK(WINAPI*)(int, HOOKPROC, HINSTANCE, DWORD))after[2])(WH_KEYBOARD_LL, NULL, NULL, 0);
  BOOL u = ((BOOL(WINAPI*)(HHOOK))after[3])(h);
  GetClipCursor(&c1); GetCursorPos(&p1);
  int same = !memcmp(&c0, &c1, sizeof c0);
  printf("ClipCursor -> %d, clip rect unchanged: %s\n", a, same ? "yes" : "NO");
  printf("SetCursorPos -> %d, cursor at (%ld,%ld) before, (%ld,%ld) after\n", b, p0.x, p0.y, p1.x, p1.y);
  printf("SetWindowsHookExW(LL kbd) -> %p, Unhook -> %d\n", (void*)h, u);
  return same && a && b && u ? 0 : 1;
}
