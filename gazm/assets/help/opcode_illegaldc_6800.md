---
short: "Undocumented 6800 encoding"
---

## ILLEGALDC · 6800 (undocumented)

Gazm models this undocumented byte as a no-op. Gazm emits only the opcode for this mnemonic. The processor also consumes 1 following byte.

Raw bytes including any padding are `fcb $dc,$00`.
