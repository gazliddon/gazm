---
short: "The emulator treats `$75` as a 3-byte no-op"
---

## ILLEGAL75 · 6800 (undocumented)

The emulator treats `$75` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $75,$00,$00    ; ILLEGAL75 as data
```

Undocumented hardware behaviour can vary.
