## Indexed addressing

### 6809

`lda 4,x` reads the byte four bytes after X. `lda ,x+` reads at X and then advances by one. `ldd ,x++` reads a big-endian word and advances by two. The index register can be X, Y, U or S.

`lda b,x` uses B as a signed displacement. For an unsigned byte use `abx` followed by `lda ,x` if changing X is acceptable. `lda [4,x]` reads through the pointer at X plus four. Indirect auto-increment requires a two-byte step.

### 6800

`ldaa 4,x` reads at X plus an unsigned byte offset from 0 through 255. Use X as the base. Advance X explicitly with `inx` when stepping through a byte array.
