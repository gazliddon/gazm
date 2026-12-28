# Williams Robotron

The main 6809 uses a column-major framebuffer. Each byte holds two pixels. Move right two pixels by adding $100 and down one row by adding one. Read the left stick through PIA port A. The right stick shares ports A and B. The frame loop polls the video counter at $CB00 and feeds the watchdog at $CBFF.

## Special Chip 1

The controller halts the CPU during a transfer. Set A to the width in bytes and B to the height in rows, then call sc1_size. It encodes each dimension using XOR 4. Set X to the screen address. Keep rectangles within the display and never request a zero dimension.

- sc1_fill takes a packed colour in B and uses a dummy ROM source. The example uses this for the screen wipe, paddle and pulse.
- sc1_save copies a screen rectangle into linear RAM at U. sc1_restore puts it back. Restore overlapping rectangles in reverse drawing order.
- sc1_draw reads row-major art from low ROM at U. Set A to dma_shape to suppress zero nibbles or dma_dst_screen for an opaque image. Set dma_colour and add dma_solid to dma_shape for a silhouette. Pad the final nibble of each row with zero when using dma_shift.

All calls may change D. Fill also changes U. Save and restore use slow mode for RAM sources. ROM draws select the overlay briefly and leave video RAM readable. Keep IRQ handlers away from the DMA registers and low-memory reads. The hardware has no pixel XOR mode.

See [Sean Riddle’s hardware investigation](https://www.seanriddle.com/blitter.html) and [MAME’s implementation](https://github.com/mamedev/mame/blob/master/src/mame/williams/williamsblitter.cpp).
