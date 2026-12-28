# Moving objects and managing their lifetime

A scene owns three linked lists. All three use the same fixed-size records.
The free list belongs to a separate pool. No interrupt follows these links.

| State | Owner | What happens on an update |
| --- | --- | --- |
| Free | Pool | Available for allocation. Its payload is cleared on take. |
| Detached | Caller | Initialise, inspect, relink or release it. |
| Active | Scene | Move once. Queue a sprite only if it fits. |
| Asleep | Scene | Every eighth update, advance eight steps and check visibility. |
| Parked | Scene | Freeze under load until explicitly restored. |

## Allocate a light

See `setup_scene` in `tests/raster/lights.gazm`. Reserve `objects_size` bytes
for the scene, `pool_size` for the pool and `count*object_size` for storage.
For eight lights this is 7 + 3 + 72 = 82 bytes. Initialise the scene with
`objects_init` and the pool with `pool_init`. Y points to the relevant header.

```asm
    ldy #storage            ; Pool header, initialised with stride object_size
    jsr pool_take
    beq !full               ; Leave the scene unchanged
    ldd #$1420              ; Column 20, row 32
    std object_x,x
    lda #1
    sta object_dx,x         ; Two pixels to the right per update
    ldd #comet
    std object_image,x
    ldy #scene
    jsr list_push           ; The active head is at offset zero
!full:
```

A fresh record has zero vertical velocity and cannot be parked until the game
sets `object_optional` to a nonzero value. Make the record visible to the
scene only after filling in the image pointer. Place image data in fixed ROM.

| Offset | Field | Unit |
| --- | --- | --- |
| 0–1 | Link | Address of next record or zero |
| 2, 3 | object_x, object_y | Byte column, pixel row |
| 4, 5 | object_dx, object_dy | Signed increments. Use $FF for −1. |
| 6–7 | object_image | Address of a 16-byte sprite |
| 8 | object_optional | Zero protects gameplay objects from parking |

Extend a record by increasing the pool stride. Begin private fields at
`object_size`. A slot cannot simultaneously belong to two lists.

## Follow it off screen and back

Call `objects_step` with Y pointing to the scene, then `objects_queue` with
X pointing to the scene and Y to the writable sprite page. B returns the number
of full-band drops. The IRQ receives positions and image addresses only.

For the light above, X reaches 147 on update 127. At 148 on update 128
the image no longer fits. The eight-tick scan transfers it to the sleeping
list. Its position stays at 148 through update 135, then advances to 156 on
update 136. At update 240 the byte wraps to 4, placing the light back in
view. It rejoins the active list and can be drawn on that update.

Both axes wrap modulo 256. The shared scan assumes constant velocity between
checks. Fast objects can cross a narrow visible interval between checks.
Run gameplay-critical motion and collisions in your own update if every
intermediate position matters. The library provides no collision response.

## Handle load and remove an object

`objects_park` searches from the active head for the first optional record.
`objects_restore` moves the most recently parked record back to the active
head. Both take Y = scene and return the record in X, or zero when none
qualifies. Sleeping records continue moving. Parked records do not.

To remove a known record, pass its live pointer in X. The detach routine
searches active, asleep and parked lists, preserving the payload and Y.

```asm
    ldy #scene
    jsr objects_detach
    beq !absent             ; No record to return
    ldy #storage
    jsr pool_release
!absent:
```

Clear any saved references. The slot can be reused immediately. The old
sprite image must stay available until the [raster renderer](raster.md)
erases it. Releasing a slot twice corrupts the pool.

## Inspect it

In `tests/raster`, run `gazm test sleeper`, `gazm test park` or
`gazm explain objects_step`. In a trusted checkout run `gazm test --machine`
to observe the transition through overload and recovery in MAME.
