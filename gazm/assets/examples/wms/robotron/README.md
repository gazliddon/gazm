# Signal Run on Williams Robotron

Move the cyan paddle with the left stick to catch the amber pulses. Each catch lights a lamp. Missing a pulse clears the streak.

```sh
gazm build
gazm test
gazm test --machine
mame robotron -rompath roms -window
```

MAME will warn about these homebrew ROM checksums. The sound CPU idles and the decoder files are placeholders. Use this set in MAME only. See [the hardware notes](docs/machine.md) and [testing guide](docs/agents.md).
