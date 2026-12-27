---
short: "Pull the saved return address into PC"
---

## RTS · 6809

Pull the saved return address into PC. Balance all pushes first.

All condition codes are unchanged.

Return a byte with its high nibble cleared.

```asm
    anda #$0f
    rts
```
