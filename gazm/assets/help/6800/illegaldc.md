---
short: "The emulator treats `$dc` as a 2-byte no-op"
---

## ILLEGALDC · 6800 (undocumented)

The emulator treats `$dc` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $dc,$00    ; ILLEGALDC as data
```

Undocumented hardware behaviour can vary.
