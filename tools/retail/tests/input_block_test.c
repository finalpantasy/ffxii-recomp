// Checks that the XInput proxy (with ffxii_pad.txt present) redirects this
// exe's ClipCursor, SetCursorPos, SetWindowsHookExW, UnhookWindowsHookEx and
// GetCursorPos import slots into itself, and only then calls them: the real
// clip rect and cursor must not change, and GetCursorPos must return the
// position the last SetCursorPos asked for. Build next to XINPUT9_1_0.dll with a one-line
// ffxii_pad.txt ('> idle 1'):  clang -O1 -o input_block_test.exe input_block_test.c -luser32
#include <windows.h>
#include <stdio.h>
extern void* __imp_ClipCursor; extern void* __imp_SetCursorPos;
extern void* __imp_SetWindowsHookExW; extern void* __imp_UnhookWindowsHookEx;
extern void* __imp_GetCursorPos;
static int Inside(void* p, HMODULE m) {
  MEMORY_BASIC_INFORMATION mi; return VirtualQuery(p, &mi, sizeof mi) && mi.AllocationBase == (void*)m;
}
int main(void) {
  void* before[5] = {__imp_ClipCursor, __imp_SetCursorPos, __imp_SetWindowsHookExW, __imp_UnhookWindowsHookEx, __imp_GetCursorPos};
  HMODULE m = LoadLibraryA("XINPUT9_1_0.dll");
  void* after[5] = {__imp_ClipCursor, __imp_SetCursorPos, __imp_SetWindowsHookExW, __imp_UnhookWindowsHookEx, __imp_GetCursorPos};
  const char* n[5] = {"ClipCursor", "SetCursorPos", "SetWindowsHookExW", "UnhookWindowsHookEx", "GetCursorPos"};
  int ok = 1;
  for (int i = 0; i < 5; i++) {
    int in = Inside(after[i], m);
    printf("%-20s slot %p -> %p, in proxy: %s\n", n[i], before[i], after[i], in ? "yes" : "NO");
    ok &= in;
  }
  if (!ok) { puts("FAIL: not redirected; nothing called"); return 1; }
  RECT c0, c1, r = {0, 0, 10, 10}; POINT p0, p1;
  BOOL (WINAPI* realget)(LPPOINT) = (BOOL(WINAPI*)(LPPOINT))GetProcAddress(GetModuleHandleA("user32.dll"), "GetCursorPos");
  GetClipCursor(&c0); realget(&p0);
  BOOL a = ((BOOL(WINAPI*)(const RECT*))after[0])(&r);
  BOOL b = ((BOOL(WINAPI*)(int, int))after[1])(1, 1);
  HHOOK h = ((HHOOK(WINAPI*)(int, HOOKPROC, HINSTANCE, DWORD))after[2])(WH_KEYBOARD_LL, NULL, NULL, 0);
  BOOL u = ((BOOL(WINAPI*)(HHOOK))after[3])(h);
  GetClipCursor(&c1); realget(&p1);
  POINT v0, v1; BOOL (WINAPI* vget)(LPPOINT) = (BOOL(WINAPI*)(LPPOINT))after[4];
  vget(&v0); ((BOOL(WINAPI*)(int, int))after[1])(411, 328); vget(&v1);
  int virt = v0.x == 1 && v0.y == 1 && v1.x == 411 && v1.y == 328;
  printf("virtual GetCursorPos: (%ld,%ld) after SetCursorPos(1,1), (%ld,%ld) after (411,328): %s\n",
         v0.x, v0.y, v1.x, v1.y, virt ? "yes" : "NO");
  int same = !memcmp(&c0, &c1, sizeof c0);
  printf("ClipCursor -> %d, clip rect unchanged: %s\n", a, same ? "yes" : "NO");
  printf("SetCursorPos -> %d, cursor at (%ld,%ld) before, (%ld,%ld) after\n", b, p0.x, p0.y, p1.x, p1.y);
  printf("SetWindowsHookExW(LL kbd) -> %p, Unhook -> %d\n", (void*)h, u);
  return same && a && b && u && virt ? 0 : 1;
}
