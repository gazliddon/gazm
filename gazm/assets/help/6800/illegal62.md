---
short: "The emulator treats `$62` as a 2-byte no-op"
---

## ILLEGAL62 · 6800 (undocumented)

The emulator treats `$62` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $62,$00    ; ILLEGAL62 as data
```

Undocumented hardware behaviour can vary.
