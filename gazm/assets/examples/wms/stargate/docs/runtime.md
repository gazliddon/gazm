# Williams 6809 support library

Start with the [tasker](tasker.md) for timed behaviour and the [object system](objects.md) for pooled movement. The [raster guide](raster.md) covers sprites, interrupts and overload. See [colour cycling](colours.md) for palette animation. Open these pages from the project root with `gazm explain tasker`, `gazm explain objects`, `gazm explain raster` and `gazm explain colours`.

## Scheduling and storage

Use a task for behaviour that waits between updates, such as a timed explosion.
Use an object for state you need to draw or collide with, such as a projectile.
One task can update many objects. Signal Run uses a simple frame loop and leaves
both modules out of the game ROM until you include them.

## Try the example

From the generated project root, run the standalone demo tests.

```sh
cd tests/runtime
gazm test
gazm test "sleep skips" --trace
gazm explain tasks_tick
gazm explain pool_take
```

Open `demo.gazm` and follow `begin_effect`, `flash` and `finish`. The example
uses two slots of six bytes each and a seven-byte scheduler, 19 bytes in total.
Startup code in a game must initialise counters and list heads. The isolated
tests start with zeroed RAM.

| Tick | What runs | Why |
| --- | --- | --- |
| 1 | flash | Newly queued tasks start with a delay of one. The callback saves a count in its slot, sets the next entry to finish and returns 2. |
| 2 | Nothing | The delay falls from two to one. |
| 3 | finish | The delay reaches zero. The callback reads the saved count and returns zero, releasing the slot. |

## Add tasks to a game

1. In the RAM section before `state_end`, reserve the header and slots. For
   eight tasks with three private bytes each, reserve 71 bytes.
2. Include the library once in fixed ROM, before the vectors. The pool must
   come first. Both modules use the caller's current origin and system stack.
3. In Signal Run, put `jsr start_timer` immediately after `jsr arena` in reset.
   After `jsr advance` in the frame loop, insert `ldy #scheduler` followed by
   `jsr tasks_tick`. Reload Y on every frame. Keep initialisation outside the loop.

```asm
; RAM
slot_size   equ task_data+3
scheduler:  rmb tasks_size
slots:      rmb 8*slot_size
timer_count equ slots+task_data    ; First slot in this single-task example

; ROM
    include "lib/pool.gazm"
    include "lib/tasks.gazm"

start_timer:
    ldy #scheduler
    ldx #slots
    lda #8
    ldb #slot_size
    jsr tasks_init
    ldx #count_down
    jsr task_spawn
    beq !full               ; Skip the effect when out of slots
    lda #30
    sta task_data,x
!full:
    rts

count_down:
    dec task_data,u
    beq !expire
    lda #1                  ; Run again on the next tick
    rts
!expire:
    clra                    ; Release this slot
    rts
```

This timer changes RAM only. In a trusted project with MAME, check that the
first slot counts down and the game still registers a catch and a miss.

```sh
gazm test --machine --frames 300 --expect timer_count=29@1 --expect timer_count=1@29 --expect timer_count=0@30 --expect score=1@122 --expect score=0@244
```

The first allocation after initialisation uses the first slot. In a larger game,
keep the pointer returned in X while the task is alive. Once the callback returns
zero, another task may immediately reuse that address.

### Callback contract

Y points to the scheduler and U to this task. A callback may use D, X, Y and U.
Balance S, preserve DP and interrupt masks, and return with RTS. A holds the
delay in ticks, from 1 to 255. Zero retires the task immediately. To change
state, store a new routine address at `task_entry,u` before returning a delay.
Only the slot persists between calls. Store private data at `task_data,u`.

The dispatcher detaches the current queue at the start of a tick. It visits
those slots once in order, including sleepers. A child queued during a callback
joins the next queue before its returning parent. The parent still occupies its
slot during the call. A full pool returns X = 0 with Z set. Test BEQ immediately
and choose whether to drop the effect or retry. No allocation waits for space.

Keep callbacks short. There is no preemption. A callback that loops forever
stalls the frame. Never call the dispatcher recursively, release a live task
manually or change a list from an interrupt. Reinitialising a pool invalidates
all its records.

## Object storage and ownership

`pool.gazm` works on its own. Reserve a three-byte header, one contiguous
block of records and a two-byte head per active list. Clear each active head
before use. For 16 objects with four payload bytes, one list costs
3 + 16 × 6 + 2 = 101 bytes.

| Routine | Inputs | Result |
| --- | --- | --- |
| pool_init | Y header, X first record, A count, B stride | Connects records in address order. Clobbers D and X. |
| pool_take | Y header | Clears one record. Returns it in X, or zero with Z set. Clobbers D. |
| list_push | Y address of head word, X detached record | Inserts at the front. Clobbers D. |
| list_pop | Y address of head word | Detaches the first record into X, preserving payload. Empty gives X = 0 and Z set. Clobbers D. |
| pool_release | Y original pool header, X detached record | Returns the record to the free list. Clobbers D. |

Keep each record in exactly one place, either free, owned by the caller or
linked into one active list. Initialise the payload before linking. To remove
a middle record, point Y at its predecessor's link word and call `list_pop`.
To free the result, check for zero, reload Y with the pool header and call
`pool_release`. Release does no ownership checks. Releasing twice can create
a cycle. See `make_object` and `recycle` in the demo.

## RAM layout and limits

| Structure | Byte offsets |
| --- | --- |
| Pool header | 0–1 free head, 2 stride |
| Object | 0–1 next link, 2 onward payload |
| Scheduler | 0–2 pool header, 3–4 queue head, 5–6 address of next insertion link |
| Task | 0–1 next link, 2–3 callback, 4 delay, 5 onward private data |

Words are big-endian. A zero pointer ends a list. Supply non-overlapping,
writable storage above address zero that fits without wrapping. Counts are
0–255. Strides include the header and range from 2 to 127 for objects and
5 to 127 for tasks. The upper limit comes from signed B indexing. Invalid
strides or a null first record initialise an empty pool.

Queue insertion and release take constant time. Taking a record clears its
entire stride. Tick cost grows with the number of live slots and the work of
callbacks that wake up. Use `gazm test --trace` on your own workload before
choosing a frame budget.
