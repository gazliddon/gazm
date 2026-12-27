---
short: "The emulator treats `$cd` as a 3-byte no-op"
---

## ILLEGALCD · 6800 (undocumented)

The emulator treats `$cd` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $cd,$00,$00    ; ILLEGALCD as data
```

Undocumented hardware behaviour can vary.
