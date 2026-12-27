---
short: "The emulator stores A over the next byte"
---

## STAIM · 6800 (undocumented)

The emulator stores A over the next byte. Gazm emits only the opcode for the mnemonic.

In the emulator model, `N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved. The flags reflect the stored value.

Show the full encoding as data. Executing it can overwrite code in RAM.

```asm
    fcb $87,$00    ; STAIM as data
```

Undocumented hardware behaviour can vary.
