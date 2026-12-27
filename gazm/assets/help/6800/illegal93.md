---
short: "The emulator treats `$93` as a 2-byte no-op"
---

## ILLEGAL93 · 6800 (undocumented)

The emulator treats `$93` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $93,$00    ; ILLEGAL93 as data
```

Undocumented hardware behaviour can vary.
