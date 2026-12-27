---
short: "The emulator stores SP over the next two bytes"
---

## STSIM · 6800 (undocumented)

The emulator stores SP over the next two bytes. Gazm emits only the opcode for the mnemonic.

In the emulator model, `N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved. The flags reflect the stored value.

Show the full encoding as data. Executing it can overwrite code in RAM.

```asm
    fcb $8f,$00,$00    ; STSIM as data
```

Undocumented hardware behaviour can vary.
