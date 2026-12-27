---
short: "The emulator treats `$b3` as a 3-byte no-op"
---

## ILLEGALB3 · 6800 (undocumented)

The emulator treats `$b3` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $b3,$00,$00    ; ILLEGALB3 as data
```

Undocumented hardware behaviour can vary.
