---
short: "The emulator treats `$fc` as a 3-byte no-op"
---

## ILLEGALFC · 6800 (undocumented)

The emulator treats `$fc` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $fc,$00,$00    ; ILLEGALFC as data
```

Undocumented hardware behaviour can vary.
