---
short: "The emulator treats `$71` as a 3-byte no-op"
---

## ILLEGAL71 · 6800 (undocumented)

The emulator treats `$71` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $71,$00,$00    ; ILLEGAL71 as data
```

Undocumented hardware behaviour can vary.
