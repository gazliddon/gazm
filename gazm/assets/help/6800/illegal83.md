---
short: "The emulator treats `$83` as a 2-byte no-op"
---

## ILLEGAL83 · 6800 (undocumented)

The emulator treats `$83` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $83,$00    ; ILLEGAL83 as data
```

Undocumented hardware behaviour can vary.
