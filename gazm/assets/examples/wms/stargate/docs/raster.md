# Raster rendering and frame budgets

Orbital Lights is a separate ROM project under `tests/raster`. It combines
the [tasker](tasker.md), [object lists](objects.md), [colour strip](colours.md)
and a two-column sprite renderer. Signal Run still uses its original loop.

## Run the demo

Run these commands from the generated project root in a trusted checkout with MAME on PATH.

```sh
cd tests/raster
gazm test
gazm test --machine
mame stargate -window -rompath roms -skip_gameinfo
```

Hold **Up** to make the foreground deliberately wait three display ticks
between updates. Watch the load bars turn amber, the small sparks disappear
and optional lights park. Release Up to recover. The title keeps cycling on
the IRQ clock. MAME reports checksum warnings for the homebrew ROMs.

## Put it in a game

Use `lights.gazm` as the wiring example. The source paths below are relative
to a game entry file inside `src/`.

1. Include `hardware.gazm`. Reserve `raster_state: rmb raster_size` in RAM
   above address zero, separate from your scene, pools and system stack.
2. Include `lib/sprites.gazm` and `lib/raster.gazm` in fixed ROM. Add
   `lib/pool.gazm` before `lib/objects.gazm` for managed objects.
3. Install `raster_irq` at the normal IRQ vector $FFF8. Replace the IRQ
   entry in the vector table. Leave the FIRQ entry separate.
4. With IRQ masked, set S, expose video RAM for reads with `clr bank`,
   initialise video and call `raster_init`. It configures the ROM PIA port B
   control register for falling CB1 edges. This example assumes no other IRQ
   sources. If sharing that PIA with sound code, preserve this configuration.
5. Optionally set the word `raster_hook` to a short line-zero callback.
   Unmask IRQ with `andcc #$ef`. Service the watchdog in foreground code.

```asm
; X = address of an immutable 16-byte bitmap. Y = command page.
next_frame:
    lda #kick
    sta watchdog
    jsr raster_begin
    beq next_frame
    ldx #comet
    ldd #$1420              ; Byte column 20, pixel row 32
    jsr sprite_queue
    jsr raster_publish
    bra next_frame
```

## Describe a sprite

Each image is four pixels wide by eight rows. Store the eight packed bytes
of its left column first, then the eight of its right column. The high nibble
is the left pixel of each pair. The renderer XORs indices into video RAM.
Zero leaves the background alone. Overlap combines indices, so two identical
pixels at the same position cancel. An unchanged background is essential.
Painting the same image twice restores it. Use a different renderer when you
need opaque layers or a background that changes under a sprite.

`sprite_queue` returns A = 0 for success, 1 for an image extending outside
the visible area and 2 for a full band. Valid origins are byte columns
3..147 and rows 7..239, inclusive. No partial clipping or odd-pixel shift is
performed. Each band accepts four images. Queue important objects first.
The IRQ copies no bitmap data, so keep images immutable until erased.

## How a frame travels

`raster_begin` returns a clean page in Y. BEQ means the preceding submission
still awaits acceptance. Build one page at a time and publish it once. The
final byte write to `raster_pending` makes a complete page available. The IRQ
never reads a partly written list. To clear the scene, publish an empty page.
To hold the current image, publish nothing.

Each page has four 17-byte bands. A band holds a count and up to four
address pairs, one video address and one bitmap pointer per command.
Three pages plus 11 bytes of control state occupy **215 bytes**.

At line zero the IRQ increments `raster_frames`, calls any frame hook and
accepts a pending page. The current page becomes the erase list, the new
page becomes the draw list and the oldest page becomes writable. Without
a submission the visible picture stays intact. At each interrupt the IRQ
erases the previous commands for one band and paints the new ones.

| IRQ scanline | Band selected by the sprite's last row |
| --- | --- |
| 0 | 192..255 |
| 64 | 0..63 |
| 128 | 64..127 |
| 192 | 128..191 |

A sprite starting at row 57 ends at 64, so it waits until line 128.
Scheduling by the bottom row lets the beam pass the whole sprite first.
Different bands are updated at different times within one refresh.

## Keep work bounded

The foreground subtracts the previous frame counter from the new one using
8-bit arithmetic. Sample at least once every 255 frames. `budget_sample`
takes A = elapsed ticks and X = address of a pressure byte initially zero.
It leaves zero elapsed unchanged, subtracts one for an on-time update and
adds two for a missed update. It returns the level in A, clamped to 0..4.

The sample game skips decorative sparks from level 2. At 4 it parks one
optional object per update. At 0 it restores one per update until the parked
list is empty. The policy belongs to the game. The library leaves world
coordinates intact. A full band and a missed deadline are independent
conditions. Check `dropped` for capacity problems.

Run `gazm test "full band" --trace` to measure four erases, four draws and
a colour change. The example measured 2,145 simulated cycles for the service
routine, including the hook. This excludes hardware interrupt entry, the PIA
acknowledgement, the vector wrapper and RTI. The test caps service time at
3,400 cycles. Larger sprites, a bigger queue or a longer hook need fresh
measurements. The machine test checks timing and recovery in MAME.

```sh
gazm test --machine --frames 80 --input up@10..28 --snapshot 8 --snapshot 24 --snapshot 62 --expect pressure=4@24 --expect pressure=0@62 --json
```
