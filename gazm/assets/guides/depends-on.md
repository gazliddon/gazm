## Building targets in dependency order

Declare producer names in the consuming target's `depends-on` array. TOML order controls report order. Independent producers can run in parallel. The consumer starts after every producer has successfully written its outputs.

```toml
[[targets]]
name = "cart"
cpu = "Cpu68000"
madmac-compat = true
project-file = "cart.s"
depends-on = ["gpu"]

[[targets]]
name = "gpu"
cpu = "CpuJagrisc"
madmac-compat = true
project-file = "gpu.s"
```

Use `writebin` in the producer to create the file named by the consumer. Gazm does not infer paths from target names. See `gazm explain filesize` for a consumer example.

Gazm rejects unknown dependencies, duplicate target names and cycles before starting the graph. A failed producer blocks its consumers even if older binaries exist. Correct the first producer error and rebuild.

`gazm check` validates in dependency order and writes no project binaries. Consumers read files already on disk, which can be missing or stale. Run `gazm build` on a clean checkout and after changing a producer to verify the complete image.
