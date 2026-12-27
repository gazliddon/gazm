---
short: "The emulator treats `$1c` as a 1-byte no-op"
---

## ILLEGAL1C · 6800 (undocumented)

The emulator treats `$1c` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $1c    ; ILLEGAL1C as data
```

Undocumented hardware behaviour can vary.
