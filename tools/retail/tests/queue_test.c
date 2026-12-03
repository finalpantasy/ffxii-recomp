// Offline check of the XInput proxy's closed-loop queue: a fake game that takes
// pad Down/Up presses from poll 400, 5 polls late. Build next to XINPUT9_1_0.dll:
//   clang -O1 -o queue_test.exe queue_test.c   then run it in that folder;
// expect counter 7, stick polls 8 (5 fixed, 3 until the "game" moves),
// "check failed" and no "mark never" and one press per step after the first in
// ffxii_pad.log.
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
typedef struct { DWORD pkt; WORD b; BYTE lt, rt; SHORT lx, ly, rx, ry; } St;
volatile uint32_t counter;
volatile unsigned char blob[512];
int main(void) {
  uintptr_t base = (uintptr_t)GetModuleHandleW(NULL);
  unsigned long long va = (uintptr_t)&counter - base + 0x120000;
  unsigned long long vb = (uintptr_t)&blob - base + 0x120000;
  for (int i = 0; i < 512; i++) blob[i] = (unsigned char)i;
  FILE* f = fopen("ffxii_pad.txt", "w");
  fprintf(f, "> idle 10\n> until down %llX 4 ge 1 9 90 200\n> until down %llX 4 ge 2\n> until up %llX 4 ge 3\n> wait %llX 4 ge 3 100\n> until down %llX 4 inc 1\n> stick 1000 -2000 5\n> stick 1000 -2000 50 %llX 4 ge 5\n> peek %llX 300\n> mark end\n> until down %llX 4 eq 99 9 1 2\n> check\n> mark never\n", va, va, va, va, va, va, vb, va);
  fclose(f);
  HMODULE m = LoadLibraryA("XINPUT9_1_0.dll");
  DWORD (WINAPI *get)(DWORD, St*) = (void*)GetProcAddress(m, "XInputGetState");
  WORD last = 0; int due = -1, stick = 0, run = 0; DWORD lastpkt = 0;
  for (int p = 1; p <= 2000; p++) {
    St s = {0}; get(0, &s);
    WORD pressed = s.b & ~last; last = s.b;
    if (pressed && p >= 400) due = p + 5;   // the "game" accepts presses from poll 400, 5 polls late
    if (p == due) counter++;
    if (s.lx == 1000 && s.ly == -2000) stick++;
    run = s.lx == 1000 ? run + 1 : 0;
    if (run == 8) counter++;  // the "game" moves after 8 polls of stick: only the conditional step gets there
    if (s.pkt != lastpkt) lastpkt = s.pkt;
  }
  printf("counter %u, stick polls %d\n", counter, stick);
  return 0;
}
