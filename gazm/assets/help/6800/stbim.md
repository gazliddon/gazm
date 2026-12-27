---
short: "The emulator stores B over the next byte"
---

## STBIM · 6800 (undocumented)

The emulator stores B over the next byte. Gazm emits only the opcode for the mnemonic.

In the emulator model, `N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved. The flags reflect the stored value.

Show the full encoding as data. Executing it can overwrite code in RAM.

```asm
    fcb $c7,$00    ; STBIM as data
```

Undocumented hardware behaviour can vary.
