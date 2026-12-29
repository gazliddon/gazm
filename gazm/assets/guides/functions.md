## Expression functions

Use `fn name(parameters) = expression` to give a calculation a name. Calls return a number during assembly and emit no instructions of their own. Use a macro when you want a sequence of statements.

### Worked example for the 6502

A C64 sprite occupies three bytes per row. This program copies four bytes into the first byte of rows 16 through 19. The repeat index and the parameter named `row` are independent.

```asm
SPRITE_ROW_BYTES equ 3
nmeye_sprite equ $5b40
nmeye_gaze equ $30de

;;; Address of the first byte of a zero-based sprite row.
fn spr_row(sprite, row) = sprite + row * SPRITE_ROW_BYTES

    org $313f
    repeat 4, row {
        lda nmeye_gaze + row,y
        sta spr_row(nmeye_sprite, 16 + row)
    }
    writebin "out.bin",$313f,24
```

The four stores address `$5B70`, `$5B73`, `$5B76` and `$5B79`. The expected 24 bytes are

```text
b9 de 30 8d 70 5b
b9 df 30 8d 73 5b
b9 e0 30 8d 76 5b
b9 e1 30 8d 79 5b
```

### Scope and sizing

Arguments are evaluated once per call in the caller's scope. Parameters shadow outer symbols. Other names resolve where the function was declared. You can call another function or declare the function later in an included file. Recursive calls, duplicate parameters and redefinitions of builtins are errors.

Calls obey the same width rules as arithmetic written at the call site. On the 6502, a known address through `$FF` can use zero page. An unresolved forward address can select the wider encoding. Use `<` to force zero page or `>` to force absolute addressing. Convert floating-point results explicitly with a function such as `round` before emission.

Put consecutive `;;;` lines immediately above a declaration. Run `gazm explain spr_row --json` in the project to read the signature and documentation.
