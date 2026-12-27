---
short: "Undocumented 6800 encoding"
---

## BRN · 6800 (undocumented)

Consume a displacement without taking a branch. Gazm emits only the opcode for this mnemonic. The processor also consumes 1 following byte.

Raw bytes including any padding are `fcb $21,$00`.
