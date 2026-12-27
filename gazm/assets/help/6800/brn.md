---
short: "The emulator consumes a signed displacement and never takes the branch"
---

## BRN · 6800 (undocumented)

The emulator consumes a signed displacement and never takes the branch. Gazm emits only the opcode for the mnemonic.

In the emulator model, all condition codes are unchanged.

Encode a skipped branch with a displacement of two.

```asm
    fcb $21,$02    ; BRN as data
```

Undocumented hardware behaviour can vary.
