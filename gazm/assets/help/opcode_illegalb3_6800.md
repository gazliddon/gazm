---
short: "Undocumented 6800 encoding"
---

## ILLEGALB3 · 6800 (undocumented)

Gazm models this undocumented byte as a no-op. Gazm emits only the opcode for this mnemonic. The processor also consumes 2 following bytes.

Raw bytes including any padding are `fcb $b3,$00,$00`.
