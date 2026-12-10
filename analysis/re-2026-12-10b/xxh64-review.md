# XXH64 review (texture-override.patch, lines 161-214)

Result: PASS. Matches the reference algorithm; no defects found.

Checked against spec:
- Primes P1..P5: all five correct.
- Init: v0=s+P1+P2, v1=s+P2, v2=s, v3=s-P1. Correct.
- Round: rotl(acc+in*P2,31)*P1. Merge: (acc^Round(0,v))*P1+P4. Correct.
- Convergence (rotl 1/7/12/18, then 4 merges); short input h=seed+P5; h+=total. Correct.
- Tail: 8-byte lanes (rotl 27, *P1, +P4); one 4-byte lane (rotl 23, *P2, +P3); 1-byte lanes (*P5, rotl 11, *P1). Correct for all remainders 1-31 (n<32 buffered tail is processed from buf).
- Avalanche: >>33 *P2, >>29 *P3, >>32. Correct.
- Streaming: partial-buffer fill, 32-byte block flush, remainder copy all correct. Digest is const and non-destructive. Update(len=0) is safe.
- Notes (not bugs): Load64/Load32 use memcpy, so little-endian only (fine on x64/ARM64 Windows). `total` counts bytes, matching spec's len.

Test: texture-xxh64-test.cpp (code copied verbatim from the patch, compiled with g++ -O2 -std=c++17).
- Vectors: ""/seed0 = EF46DB3751D8E999, ""/seed 2654435761 = AC75FDA2929B17EF, "a" = D24EC4F1A98C6E5B, "abc" = 44BC2CF5AD770999. All ok.
- Cross-check vs an independent one-shot implementation: lengths 0..300, 4 seeds, 9 chunkings (1,3,7,8,31,32,33,100,whole): 10836 comparisons, 0 mismatches.
- Caveat: "a"/"abc"/PRIME32 vectors are from memory of published values; they matched, so they are corroborated by the independent implementation.
