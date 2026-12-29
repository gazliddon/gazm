## filesize("path")

Return the current length of a binary file in bytes. The path uses the same search paths and variable expansion as `incbin`. Gazm records the file as an input and reads its size again on subsequent assemblies, including warm IR builds.

### Packing a record on the 68000

```asm
    org 0
macro gpu_program(filename) {
    dc.l $f03000,filesize(filename)
    incbin filename,0,filesize(filename) & ~3
}
fastvector:
    gpu_program "gpu.bin"
    writebin "out.bin",0,*-fastvector
```

With MADMAC compatibility enabled and input bytes `01 02 03 04 E4 00`, the output is `00 F0 30 00 00 00 00 06 01 02 03 04`. The header records six bytes. The mask selects only complete longwords for this specific format. Verify any discarded padding in the project before using that rule. Plain `incbin "gpu.bin"` includes every byte.

If Gazm cannot find the file, check the search paths. For files produced by another target see `gazm explain depends-on`. Pass a quoted filename to a macro parameter used as a path.
