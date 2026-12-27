---
short: "Undocumented 6800 encoding"
---

## JSRUNDOC · 6800 (undocumented)

Call a subroutine using a direct-page address. Gazm emits only the opcode for this mnemonic. The processor also consumes 1 following byte.

Raw bytes including any padding are `fcb $9d,$00`.
