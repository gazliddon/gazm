## Indexed addressing

### 6809

`lda 4,x` reads the byte four bytes after X. `lda ,x+` reads at X and then advances by one. `ldd ,x++` reads a big-endian word and advances by two. The index register can be X, Y, U or S.

`lda b,x` uses B as a signed displacement. For an unsigned byte use `abx` followed by `lda ,x` if changing X is acceptable. `lda [4,x]` reads through the pointer at X plus four. Indirect auto-increment requires a two-byte step.

For PC-relative displacements, `lda 5,pc` picks the shortest encoding. Use
`lda <5,pc` to force a signed 8-bit displacement or `lda >5,pc` to force
16 bits. The same widths work inside brackets, as in `lda [>5,pc]`.

Without a base register, brackets specify the absolute address of a 16-bit
pointer. Both `lda [5]` and `lda [>5]` read that pointer at $0005.
The instruction always contains a 16-bit address, even on the direct page.

### 6800

`ldaa 4,x` reads at X plus an unsigned byte offset from 0 through 255. Use X as the base. Advance X explicitly with `inx` when stepping through a byte array.
