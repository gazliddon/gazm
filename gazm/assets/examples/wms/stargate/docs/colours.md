# Colour cycling on the Stargate board

A video byte stores two four-bit **indices**. A palette byte sets the colour
of every pixel using one index. Change that byte once and all those pixels
change together. Orbital Lights draws the title and rails once at boot.
The IRQ moves a window through a strip of colours, making highlights travel
across those stationary pixels.

## Choose a colour

The board accepts **BBGGGRRR**. Red and green use 0..7 and blue uses 0..3.
Pack the value as `(blue << 6) | (green << 3) | red`.

| Palette byte | Colour |
| --- | --- |
| $00 | Black |
| $07 | Red |
| $38 | Green |
| $C0 | Blue |
| $F8 | Cyan |
| $FF | White |

Writing `$44` to video RAM selects slot 4 for both pixels. Writing `$44`
to a palette address sets a colour with blue 1, green 0 and red 4. Keep
those uses separate when diagnosing an unexpected colour.

## Follow the two clocks

In `tests/raster/display.gazm`, `inks` holds pixel pairs from $44 to $FF.
`spectrum` is a twelve-byte colour strip repeated twice. Slot 4 initially
shows the first colour. At phase 1 it shows the second, while slot 15 wraps
around to the first. Two copies allow six consecutive word loads without a
wrap check inside the copy.

| Slots | Owner | Timing |
| --- | --- | --- |
| 0 | Background | Black |
| 1 and 2 | Moving lights and pressure meter | Fixed |
| 3 | blink task | Changes every 20 foreground updates |
| 4..15 | cycle_palette frame hook | Advance every fourth video frame |

One complete cycle takes 48 video frames. Holding Up slows the tasker while
the IRQ keeps cycling. The palette phase wraps independently of the 8-bit
frame counter.

## Use it in a project

Include `hardware.gazm` and `lib/colours.gazm`. Reserve a byte named `hue`
and clear it at reset. Supply a doubled strip. Initialise palette slots 4..15
from the first copy if you want phase zero visible immediately.

```asm
spectrum:
    repeat 2, copy {
        fcb $c3,$cc,$d6,$df,$9f,$77,$3f,$7c,$fa,$f8,$e8,$d9
    }

cycle_palette:
    lda raster_frames
    bita #3
    bne !done
    ldx #spectrum
    ldb hue
    jsr colours_rotate
    stb hue
!done:
    rts
```

Set `raster_hook` to the address of `cycle_palette` after `raster_init`,
before enabling IRQ. `colours_rotate` takes X = strip, B = phase 0..11,
writes slots 4..15 and returns the next phase in B. It clobbers A and X.
Use a mask of 1 for a step every two frames or 7 for every eight. For
other intervals use a countdown. To reverse the apparent direction, reverse
the order of the indices in the artwork.

The hook runs before the visible picture. Keep it short. Do not let another
task write those same slots. Outside this renderer you can call the routine
during your own blanking interval.

## Check it

From `tests/raster` run `gazm test palette --trace` and `gazm test "last phase"`.
The machine test samples a rail pixel before and during overload. Its RGB
colour must change while its video byte stays $44. For a visual comparison
in a trusted checkout, run the following command.

```sh
gazm test --machine --frames 20 --snapshot 8 --snapshot 20 --expect hue=5@20
```
