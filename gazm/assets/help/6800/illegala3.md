---
short: "The emulator treats `$a3` as a 2-byte no-op"
---

## ILLEGALA3 · 6800 (undocumented)

The emulator treats `$a3` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $a3,$00    ; ILLEGALA3 as data
```

Undocumented hardware behaviour can vary.
