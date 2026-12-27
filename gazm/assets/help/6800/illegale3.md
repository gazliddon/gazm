---
short: "The emulator treats `$e3` as a 2-byte no-op"
---

## ILLEGALE3 · 6800 (undocumented)

The emulator treats `$e3` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $e3,$00    ; ILLEGALE3 as data
```

Undocumented hardware behaviour can vary.
