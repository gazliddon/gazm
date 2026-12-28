# Williams-style tasker

A task is a small record describing **what to call next** and **how many updates
to wait**. Each call starts at a routine's first instruction. To continue a
sequence later, save its state in the record and return. Nothing saves the
program counter, CPU registers or a private stack between calls.

The division of work comes from the Williams games. The active queue, delay
and next entry correspond to the dispatch and sleep mechanisms in Stargate,
Defender and Robotron. This library uses ordinary subroutine calls, a separate
queue for the next tick and an explicit failure result for exhausted storage.
It implements its own record format.

## Follow a real task

In Orbital Lights, open `tests/raster/lights.gazm` and follow these labels.

1. **setup_scene** supplies a seven-byte scheduler header and one five-byte slot
   to `tasks_init`. It passes the address of `blink` in X to `task_spawn`.
2. **frame** loads Y with the scheduler address and calls `tasks_tick` once
   per foreground update. The dispatcher detaches the current queue.
3. **blink** first runs on tick 1. It changes palette slot 3, loads A with
   20 and returns. The dispatcher keeps its entry address and delay.
4. Ticks 2 through 20 decrement the delay. On tick 21 the task runs again.
   Holding Up slows these updates. The separate [palette cycle](colours.md)
   runs on the video clock and keeps its speed.

An update is whatever your game defines as one call to `tasks_tick`. For a
timer tied to the display, count video ticks separately. Skipping updates
stretches a task's delay in real time.

## Write a task

```asm
; Reserve task_data+1 bytes per slot for one byte of private state.
start_burst:
    ldy #scheduler
    ldx #burst
    jsr task_spawn
    beq !full
    lda #3
    sta task_data,x
!full:
    rts

burst:
    dec task_data,u
    beq !finish
    lda #4
    rts
!finish:
    clra
    rts
```

The three calls occur on ticks 1, 5 and 9. The first two return 4. The third
returns 0, releasing the slot. To change behaviour instead, load X with a
new routine's address, store X at `task_entry,u`, then return a nonzero delay.

| Operation | Supply | Result |
| --- | --- | --- |
| tasks_init | Y header, X storage, A count, B stride | Empty queue, all slots free |
| task_spawn | Y header, X entry | X points to cleared slot with header set. BEQ means full. |
| tasks_tick | Y header | Runs each due task once. Preserves Y and uses D, X and U. |
| Callback | Y header, U slot | Return with RTS and A = 0 to retire or 1..255 to sleep. |

A callback may spawn a child. The child starts on the next tick even if its
parent retires. The parent still occupies a slot during the call. Balance S,
preserve DP and the interrupt masks, and keep callbacks short. Never dispatch
recursively. One blocked callback stalls every other foreground task.

## Connect behaviour to an object

A [scene object](objects.md) has a separate lifetime. Reserve two private
bytes per task and store the object pointer there. Load it with
`ldx task_data,u` in the callback. If the callback owns the object, detach
and release it before retiring. When another routine owns it, agree who will
cancel the task before reusing the record. A nonzero pointer alone cannot
tell you that a record still belongs to this task.

## Verify timing

From the project root run the following commands.

```sh
cd tests/runtime
gazm test "sleep skips" --trace
gazm test "child"
gazm explain tasks_tick
```

See [runtime](runtime.md) for the RAM layout, the runnable two-stage callback
and the full instructions for adding the tasker to Signal Run.
