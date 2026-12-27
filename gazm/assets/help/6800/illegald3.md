---
short: "The emulator treats `$d3` as a 2-byte no-op"
---

## ILLEGALD3 · 6800 (undocumented)

The emulator treats `$d3` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $d3,$00    ; ILLEGALD3 as data
```

Undocumented hardware behaviour can vary.
