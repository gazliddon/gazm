---
short: "The emulator treats `$f3` as a 3-byte no-op"
---

## ILLEGALF3 · 6800 (undocumented)

The emulator treats `$f3` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $f3,$00,$00    ; ILLEGALF3 as data
```

Undocumented hardware behaviour can vary.
