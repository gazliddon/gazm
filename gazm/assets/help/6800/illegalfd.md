---
short: "The emulator treats `$fd` as a 3-byte no-op"
---

## ILLEGALFD · 6800 (undocumented)

The emulator treats `$fd` as a 3-byte no-op. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $fd,$00,$00    ; ILLEGALFD as data
```

Undocumented hardware behaviour can vary.
