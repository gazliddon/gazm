---
short: "The emulator saves the return address and calls a direct-page routine"
---

## JSRUNDOC · 6800 (undocumented)

The emulator saves the return address and calls a direct-page routine. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Encode a call to `$0080`. The destination must contain a valid routine.

```asm
    fcb $9d,$80    ; JSRUNDOC as data
```

Undocumented hardware behaviour can vary.
