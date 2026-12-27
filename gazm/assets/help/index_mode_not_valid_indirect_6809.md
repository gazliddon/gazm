---
short: "Invalid indirect index mode"
---

## Invalid indirect index mode

An indirect load reads a two-byte pointer. Use `lda [,y++]` to advance Y by two or `lda [,--y]` to decrement it first. Single steps such as `[,y+]` require direct indexing without brackets.
