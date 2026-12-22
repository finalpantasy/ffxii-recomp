// Module side: one stub per engine function; code_module.cpp fills the slots.
    .bss
    .balign 8
    .globl ffxii_slots
ffxii_slots:
#define FFXII_FN(s) ffxii_slot_##s: .quad 0;
#include "code_symbols.inc"
#undef FFXII_FN
    .globl ffxii_slots_end
ffxii_slots_end:

    .text
#define FFXII_FN(s) .globl s; .p2align 4; s: jmpq *ffxii_slot_##s(%rip);
#include "code_symbols.inc"
#undef FFXII_FN
