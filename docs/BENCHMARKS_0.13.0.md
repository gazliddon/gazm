# Gazm 0.13.0 build measurements

Release CLI builds on this Mac. Each cell is median wall time in milliseconds including startup, assembly, binary writes and shutdown. The comparison uses master 6dff83c and candidate 3038823 with sibling crates bae8609. There were five warmups per case and 60 measured rounds in shuffled order. OS file caches were warm. Empty IR means the entire Gazm IR directory was absent before each build. Both binaries used default Rayon settings.

| Project | Master | 0.13 uncached | Empty IR | Warm IR |
| --- | ---: | ---: | ---: | ---: |
| Stargate, 6809 and 6800 | 9.86 | 10.20 | 11.00 | 9.30 |
| Dropzone, 6502 | 6.29 | 6.23 | 7.40 | 5.79 |
| Pac-Man, Z80 single | 4.78 | 4.77 | 5.57 | 3.98 |
| Pac-Man, Z80 modular | 4.57 | 4.57 | 5.67 | 4.31 |
| T2K, 68000 and JRISC | 9.23 | 10.04 | 12.32 | 9.03 |

All outputs were removed before each timed run and compared byte for byte with fixture references afterwards. This includes 13 Stargate ROMs, the Dropzone image, the whole and four split Pac-Man images, and 14 T2K target outputs. The T2K comparison is against assembled fixtures. A separate combined build of the nine GPU programs reproduced the 23,396-byte reference pack. These checks do not execute a game.

## Editing one source file

Thirty measured builds after five warmups. A changed trailing comment forced one cache miss without changing emitted bytes.

| Project | Edited file | 0.13 uncached | 0.13 default |
| --- | --- | ---: | ---: |
| Stargate | terrain.gazm | 9.38 | 8.73 |
| Dropzone | game.gazm | 6.10 | 7.04 |
| Pac-Man single | game.gazm | 4.76 | 5.10 |
| Pac-Man modular | timers_and_inputs.gazm | 4.29 | 4.26 |
| T2K | main.s | 10.16 | 11.29 |

Warm builds were faster in all five cases. The T2K difference was small. Cold cache creation and rewriting a dominant file can be more expensive than parsing. Use `--no-cache` for a one-off build or when measuring that trade-off.
