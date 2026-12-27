---
short: "The emulator treats `$3c` as a 1-byte no-op"
---

## ILLEGAL3C · 6800 (undocumented)

The emulator treats `$3c` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $3c    ; ILLEGAL3C as data
```

Undocumented hardware behaviour can vary.
