# Testing the game

Use `gazm test` for CPU routines and `gazm test --machine` for the SC1, controls and display. The CPU-only tests can check register writes but do not execute the transfer. The MAME test checks paddle pixels, movement, scoring and a miss. Put additional deterministic checks in tests/play.lua. Use `gazm explain` with a diagnostic code for assembler help.
