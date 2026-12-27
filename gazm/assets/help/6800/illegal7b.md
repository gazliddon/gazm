---
short: "The emulator treats `$7b` as a 3-byte no-op"
---

## ILLEGAL7B · 6800 (undocumented)

The emulator treats `$7b` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $7b,$00,$00    ; ILLEGAL7B as data
```

Undocumented hardware behaviour can vary.
