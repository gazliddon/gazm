---
short: "Branch target out of range"
---

## Branch target out of range

A short branch can reach from −128 to +127 bytes relative to the next instruction. On the 6809, use a long form such as `lbne`. On the 6800, invert the condition and branch over a `jmp` to the target.
