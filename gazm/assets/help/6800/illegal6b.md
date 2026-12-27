---
short: "The emulator treats `$6b` as a 2-byte no-op"
---

## ILLEGAL6B · 6800 (undocumented)

The emulator treats `$6b` as a 2-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $6b,$00    ; ILLEGAL6B as data
```

Undocumented hardware behaviour can vary.
