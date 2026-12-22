// Engine side of the game code module (code_module.cpp): the addresses handed
// to the module, and stubs for the translated functions the engine calls.
    .section .rdata,"dr"
    .balign 8
    .globl ffxii_engine_functions
ffxii_engine_functions:
#define FFXII_FN(s) .quad s;
#include "code_symbols.inc"
#undef FFXII_FN
    .globl ffxii_engine_functions_end
ffxii_engine_functions_end:
    .globl ffxii_lifted_vas
ffxii_lifted_vas:
#define FFXII_LIFTED(s, va) .quad va;
#include "code_symbols.inc"
#undef FFXII_LIFTED
    .globl ffxii_lifted_vas_end
ffxii_lifted_vas_end:

    .bss
    .balign 8
    .globl ffxii_lifted_slots
ffxii_lifted_slots:
#define FFXII_LIFTED(s, va) ffxii_slot_##va: .quad 0;
#include "code_symbols.inc"
#undef FFXII_LIFTED

    .text
#define FFXII_LIFTED(s, va) .globl s; .p2align 4; s: jmpq *ffxii_slot_##va(%rip);
#include "code_symbols.inc"
#undef FFXII_LIFTED
