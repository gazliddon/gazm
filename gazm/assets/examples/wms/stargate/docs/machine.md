# Williams Stargate hardware for Signal Run

See `src/hardware.gazm` for the named boundaries and I/O masks. The main board uses a 1 MHz 6809E. The separate sound board uses a 6800-family processor. This project polls the controls and raster with IRQ and FIRQ masked. It draws directly into video RAM.

## Main CPU map

| Address | Meaning in this example |
| --- | --- |
| $0000–$8FFF | Lower nine ROMs overlay screen reads when bit 0 of $C900 is set. Reset clears the bit. |
| $0000–$97FF | Video RAM. Only part of this area appears on screen. |
| $9800–$BFFF | Work RAM. Game state starts at $9800. The last 256 bytes ($BF00–$BFFF) are reserved for the system stack. |
| $C000–$C00F | Sixteen palette entries, packed BBGGGRRR. |
| $C804–$C807 | Widget PIA. A data, A control, B data, B control. |
| $C80C–$C80F | ROM board PIA, including the sound interface. Unused here. |
| $C900 | Bank and screen control. Keep program execution in fixed ROM while switching. |
| $CB00 | Video counter. The loop waits for bit 7 to rise and then clear. |
| $CBFF | Write $39 regularly to service the watchdog. |
| $D000–$FFFF | Three fixed ROMs. Code starts at $F000 and the reset vector is at $FFFE. |

The empty stack pointer is `stack_top` ($C000). The 6809 decrements S before storing, so the first byte goes to $BFFF. The reservation documents the limit. It cannot stop a runaway push at runtime. Keep stack depth within 256 bytes, including return addresses and interrupt frames.

## Pixels and inputs

Video RAM spans 304 × 256 pixels. The MAME driver shows 292 × 240, with inclusive X bounds 6–297 and Y bounds 7–246. Add `screen_left` and `screen_top` to convert a visible coordinate to a hardware coordinate. The first visible byte is `visible_origin` ($0307). The top-left visible pixel is in its high nibble.

For hardware pixel coordinates, the byte address is `(x / 2) * 256 + y` using integer division. The even pixel uses the high nibble. Adding one goes down a row. Adding $100 moves two pixels right. X in the game state counts **byte columns**. For example, the paddle starts at column $10, row $74. Writing $22 at $1074 draws two cyan pixels.

At reset, both widget ports are inputs. Control bit 2 selects the data register. Set A control to $04 and B control to $3C for player one. Read Down from bit 7 of A and Up from bit 0 of B. Both are active high. Up wins when both are held.

## State and output images

| RAM | Label | Meaning |
| --- | --- | --- |
| $9800 | paddle_y | Top of the 16-row paddle, 36 through 204 |
| $9801 | pulse_x | Left byte column of the pulse |
| $9802 | pulse_y | Top of the four-row pulse |
| $9803 | score | Number of lit lamps, 0 through 8 |
| $9804 | pace | Game tick modulo 256 |

The main target writes twelve 4 KiB images. Two 512-byte decoder placeholders use scratch space at $9000 outside the main ROM outputs. The sound target assembles `src/sound.gazm` independently for the 6800 family. Its 2 KiB ROM maps at $F800–$FFFF. Its reset vector enters a silent idle loop.

Inspect the local driver with `mame -listdevices stargate` and `mame -listroms stargate`. Other Williams machines can have different banking, controls and sound ROM sizes.
