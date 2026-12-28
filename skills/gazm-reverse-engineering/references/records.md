# Optional record layouts

A project can omit records.toml. A record describes a view of related bytes. Verify each field address against independent evidence before interpreting it.

```toml
[records.channel]
count = 4
base = 0x2400
stride = 8
[records.channel.fields]
pitch = { offset = 2 }
volume = { offset = 5 }

[records.column]
count = 32
[records.column.fields]
height = { offset = 0x3000 }
colour = { offset = 0x3100 }
```

Byte address = base + offset + index × stride. Base defaults to zero, stride to one. A field may override stride. Index 3 gives channel pitch at $241A and column colour at $3103. `special = { lead = 0 }` in a record names an index. A fixed index can be reused during play. Track allocation and lifetime separately.

`inspect_record` reads the image by default. Null means the byte is outside it. `live=true` pauses VICE to read RAM. The current 6502 adapter supports up to 64 byte fields per record. Follow linked lists and dynamic pointers explicitly.

## Interpreting several fields together

An optional views table gives names to decoded values. The field list determines byte order, including for discontiguous tables.

```toml
[records.ranking]
count = 8
[records.ranking.fields]
low = { offset = 0x4000 }
high = { offset = 0x4100 }
letter = { offset = 0x4200 }
[records.ranking.views]
points = { format = "packed_bcd", fields = ["high","low"] }
tag = { format = "text", fields = ["letter"], first = 0x41, alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ" }
```

Packed decimal accepts one to nine bytes in most-significant-first order. Text maps consecutive bytes starting at first to Unicode characters in alphabet. Unavailable data returns null. Invalid nibbles and unmapped characters produce a per-view error. Check the raw bytes as well as decoded values. Distinguish image contents before startup, initialised memory and live updates.

For pointer tables use `target = { format = "hex", fields = ["high","low"] }` in the views table. List one to eight fields in display order. A split or little-endian pointer then displays with its leading zeroes. Verify the address space and banking before following it. A value can point at live I/O even when adjacent entries are ordinary data addresses.
