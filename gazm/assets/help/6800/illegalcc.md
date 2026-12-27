---
short: "The emulator treats `$cc` as a 3-byte no-op"
---

## ILLEGALCC · 6800 (undocumented)

The emulator treats `$cc` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $cc,$00,$00    ; ILLEGALCC as data
```

Undocumented hardware behaviour can vary.
