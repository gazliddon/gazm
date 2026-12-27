# Editing and testing the game

## Pick a small change

| Task | Start here | Observable result |
| --- | --- | --- |
| Movement | `move` in `src/main.gazm` | Up decreases Y. Down increases it. The paddle stays between the rails. |
| Collision | `advance` | With paddle Y at 116, pulse Y from 113 through 131 hits. Both adjacent values miss. |
| Drawing | `paint`, `pulse`, `meter` | Old pixels disappear, two columns draw, lit lamp bytes read $44. |
| Colour | `colours` | Palette changes affect every pixel using that index. |
| Boot and banking | `reset`, `src/vectors.gazm`, `src/hardware.gazm` | Reset points to fixed ROM. Screen reads return video RAM. |

## Get feedback

1. Write down the expected behaviour, including one boundary case. For a movement change, try a held input at the upper limit.
2. Run `gazm -e build` from the project root. Fix the first error and rebuild. A successful build only checks assembly and output.
3. Run `gazm test paddle --trace` for focused feedback. Inspect the source lines and cycle costs. Run `gazm test` for all main routines and `gazm test --target sound` for the sound ROM. Use `gazm test --failed` to repeat failures.
4. In a trusted checkout run `gazm test --machine`. It rebuilds, drives the MAME inputs and reads RAM and pixels. The test synchronises on the first game tick after reset. The first pulse is caught at tick 122 and the second misses at tick 244.
5. On failure, check the printed frame, address and expected and actual values. Read `build/play.log` if the test never starts. A clock failure points to the wait loops, watchdog, or too much frame work. A correct score with wrong pixels points to drawing or banking.
6. Inspect the latest image in `build/snap/stargate/` for visual changes. Run the game interactively for feel. The scripted test samples a few addresses and cannot judge playability.

The machine test in `tests/play.lua` reads addresses from the symbol file Gazm exports for this run. Keep it in sync with deliberate memory layout or rule changes. Retain a failing case before fixing a bug. If MAME is unavailable, report which routine tests passed and that the machine test was skipped.

## Routine contracts

Document inputs, clobbered registers, permitted writes and worst-case work for new hot routines. For example, `paint` takes packed colour in A, a nonzero height in B and a video address in X. It writes B rows at X and X+$100, advances X by the height and leaves B zero. A starting count of zero would run 256 iterations. Check bounds before entering the loop.
