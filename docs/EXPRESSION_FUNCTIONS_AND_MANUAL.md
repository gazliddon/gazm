# Expression functions and the offline manual in Gazm 0.13.0

A single-expression function computes a number during assembly. A call emits no instructions. Use a macro for a sequence of statements.

## Reproduce the 6502 sprite example

Create the two files below in an empty directory. Run `gazm build` and inspect `gaze.bin` with `od -An -tx1 -v gaze.bin`. The example needs no external image.

**gazm.toml**

```toml
[[targets]]
name = "main"
cpu = "Cpu6502"
project-file = "main.gazm"
mem-size = 65536
```

**main.gazm**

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
    writebin "gaze.bin", $313f, 24
```

Each sprite row occupies three bytes. The four stores address the first bytes of rows 16 through 19 at `$5B70`, `$5B73`, `$5B76` and `$5B79`. The output at `$313F–$3156` matches the original inline arithmetic byte for byte.

```text
b9 de 30 8d 70 5b
b9 df 30 8d 73 5b
b9 e0 30 8d 76 5b
b9 e1 30 8d 79 5b
```

## Scope and operand widths

The repeat index is evaluated in the caller's scope. Inside the function the parameter named `row` holds the argument value and `SPRITE_ROW_BYTES` resolves in the declaration's scope. Functions can call other functions and can be declared later or in an include. Gazm diagnoses recursive calls, duplicate parameters, builtin name collisions and incorrect argument counts.

The usual instruction sizing rules apply. A known 6502 address up to `$FF` can select zero page. An unresolved forward reference can require absolute addressing. Use `<` or `>` to force the width where necessary. Convert floating-point values explicitly before integer emission. See the [function guide](../gazm/assets/guides/functions.md).

## Look up a function or export the manual

Run `gazm explain spr_row --json` in this project to see the signature and the documentation from the preceding `;;;` comment. The language server also uses this information for hover and definition lookup.

Run `gazm explain syntax --cpu 6502` for the processor guide. Use `gazm docs build --out manual` to export the built-in catalogue from any directory. Open `index.html` offline, read `manual.md`, or use `topics.json` for tools. The JSON records the schema version, Gazm version and source revision. The export excludes private project symbols.

## Regression tests

Run `cargo test -p gazm --test build_inputs` at the workspace root. The [integration tests](../gazm/tests/build_inputs.rs) check the sprite bytes, forward references, scope, invalid calls, executable guide examples and the separation between project help and exported topics.
