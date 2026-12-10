# after-credits (static, 2026-12-10, capped; no runs)
Tools: re/bin dis64/callers64/xref64/xstr64 on FFXII_TZA.exe.

## Result
[0x1FD4954]=1 is consumed by 0x22974E, which is NOT title/"The End"/save code. It is the tick handler of a generic
fade-over overlay mode (handler 0x229590, registered by sub_2282F0+0x3E at 0x22832E). Evidence: no title/save code in the chain.
0x229590 dispatches on event id [rdx]: 1 -> 0x22995A (enter: state [rbp+0xC0]=0, [rbp+0xC8]=[evt+8], [rbp+0xCC]=0, [rbp+0xC4]=1,
clears several 0x2E1C20 flags); 2 -> 0x22974E (tick); 4 -> 0x229614 (draw); 0x11 -> 0x229605 sets state=3 (close request);
event 0x14 -> writes dword [0x1FD46FC]=5, qword [0x1FD4940]=0.

## State machine 0x22974E (state = dword [rbp+0xC0])
- 0: if [0x1FD4954]==0 return. Else clear it, start fade 0x2CCD40({id 3, r14, 100 frames, 0}); state=1; [rbp+0xC8]=1. (0x229906..0x229955)
  Same fade is also started at 0x229A98 (draw path, state=1) with r14 = string 0x908B40 or 0x908B50 (choice at 0x229A5C..0x229A70).
- 1: wait until 0x2CCC70(3) != 0 (fade slot 3 object [+0xE8] done; returns 1 if no object). Then log string 0x908B90, [rbp+0xCC]=1,
  [rbp+0xC4]=0x25A850() (saved value), 0x25A880(0), 0x226BD0(0xF) check -> maybe 0x2DF370(0x3F,..), [0x1E027FC]=1, 0x17E720(1),
  if 0x229EA0()!=5 (byte [0x2064AD3]) then 0x183200(1)+0x182FF0(1); if 0x181DD0() then 0x181E10(1). state=2. (0x229852..0x229901)
- 2: idle, returns. Waits for external event 0x11 (-> state 3).
- 3: if [rbp+0xCC]: undo (0x226BD0(0xF), 0x2DF370(0x3F), 0x183200(0), 0x182FF0(0), 0x25A880([rbp+0xC4]), 0x181DD0/0x181E10(0)); 0x2CCBC0(4,-1); state=4. (0x2297E5..0x22984D)
- 4: clear event flags 0xE,0xF,6?,0x14.. via 0x2E1CA0, 0x17E720(0), 0x245020(rbp) (mode exit), state=0. (0x22976F..0x2297BF)
So after the credits movie: ~100-frame fade (id 3) -> restore/hold state 2 -> mode stays until event 0x11 closes it -> mode exit.
What posts event 0x11, and what mode comes next (title vs field), was NOT traced (no caller found by callers64; it is an event-queue id).
0x229EA0 reads byte [0x2064AD3]; 0x229AD0 sets [0x1FD4950]=1 (unrelated sibling flag).

## Who starts the credits movie (partial)
Movie start chain: 0x35B840 -> 0x1848A0 (35B8B5) -> 0x1B82F0 (jmp at 0x1848B7). 0x35B840 prologue: 0x37B470(-1), 0x267310,
0x2E1C20 flag clears, 0x2DF980(0x1C, 2*id+1), arg ecx=movie id (edi), then ends with jmp 0x183070. It has 0 direct callers and 0
data pointers (callers64/xref64), so it is reached via a table not seen by the tools (indirect; e.g. script syscall table
0x1EED720 entry or vtable outside .pdata). Not linked to ttl_b01 CALL 0x1FF. The stop-side 0x35B8D0 mirrors it (0x1848E0).

## Live checks to resolve the rest
1. Break/log write of [0x1FD4954] and [rbp+0xC0] transitions; log events passed to 0x229590 (id 0x11 sender via return address).
2. Break on 0x35B840 entry to see the caller (return address) and movie id for the credits.
3. Screenshot after state 4 to see title vs "The End".
