#!/usr/bin/env python3
"""Compile the 26 Jan 1994 T2K sources with Gazm and compare to a local cartridge."""
import argparse
from pathlib import Path
import re
import struct
import subprocess
import tempfile

# YAKGPU.S order, linked names and unrounded GPU image sizes.
GPU = [
    ("llama", "fastvector", 2690), ("goat", "xvector", 3142),
    ("antelope", "demons", 3656), ("camel", "parrot", 1674),
    ("xcamel", "xparrot", 3378), ("stoat", "texter", 758),
    ("ox", "bovine", 2620), ("horse", "equine", 2890), ("donky", "equine2", 2528),
]
# Half-open cartridge offsets. The archive lacks DIGITS.S and OBJ2D.DAT.
SECTIONS = {
    "yak": (0x2000, 0x159A6),
    "tables": (0x15A46, 0x181EA),
    "fonts": (0x197FA, 0x1A398),
    "video": (0x1A398, 0x1A450),
    "loader": (0x1A450, 0x1A526),
}


def gpu_source(name, text):
    # Translate the older macro syntax and Jaguar SDK register spellings.
    text = text.replace("@@", r"\~").replace("@", "\\")
    text = re.sub("stopgpu", "StopGPU", text, flags=re.I)
    text = re.sub(r"\bCMD\b", "cmd", text)
    for old, new in (
        ("blitdef.inc", "blit.inc"), ("jagdef.inc", "jaguar.inc"),
        ("GPU_RAM", "G_RAM"), ("GPUCTRL", "G_CTRL"),
        ("BLIT_A1PIXELF", "A1_FPIXEL"), ("BLIT_A1INCF", "A1_FINC"),
        ("BLIT_A1", "A1_"), ("BLIT_", "B_"), ("WIDTH384", "WID384"),
        ("BUFFER", "buffer"), ("SINEBASE", "sinebase"),
        ("A2MASK|", "$8000|"),  # flag bit, distinct from the A2_MASK address
    ):
        text = text.replace(old, new)
    if name in ("llama", "goat"):
        # The replacement jaguar.inc already defines the GPU registers.
        text = re.sub(r'(?im)^[ \t]*include\s+"gpudef.inc".*$', "", text)
        for symbol in ("GPU_SCREEN", "WIDTH", "HEIGHT"):
            text = text.replace(symbol, symbol.lower())
        for symbol in re.findall(r"(?im)^\s*(\w+)\s+REGEQU", text):
            if symbol != "UNDRAW":  # undraw is also a branch label
                text = re.sub(r"\b" + symbol + r"\b", symbol.lower(), text, flags=re.I)
    if name == "ox":
        # The later z_max register shadows the earlier RAM address.
        text = text.replace("z_max EQU", "z_limit EQU").replace("#z_max,", "#z_limit,")
    if name == "antelope":
        text = re.sub(r"(?im)^\s*loop_add\s+REGEQU .*", "", text, count=1)
    return text + f'\nimage_end:\n writebin "{name}.bin",$f03000,image_end-$f03000\n'


def prepare(src, sdk, out):
    def read(name):
        return (src / name.upper()).read_text(encoding="latin1")

    def write(name, data):
        (out / name).write_text(data, encoding="utf-8")

    targets = []

    def target(name, data, gpu=False):
        write(name + ".s", data)
        cpu = "CpuJagrisc" if gpu else "Cpu68000"
        targets.append(f'[[targets]]\nname="{name}"\nproject-file="{name}.s"\n'
                       f'cpu="{cpu}"\nmem-size=16777216\nmadmac-compat=true\n')

    for header in ("jaguar.inc", "joypad.inc", "blit.inc", "gpu.inc"):
        write(header, (sdk / header.upper()).read_text(encoding="latin1"))
    for include in ("eeprim.s", "sines.dat", "rantab.dat", "moomoo.dat", "obj2d.s",
                    "afont.s", "bfont.s", "cfont.s", "afont.dat", "bfont.dat", "cfont.dat"):
        write(include, read(include))

    # Resolve the original link map without using any bytes from the reference ROM.
    symbols = dict(VideoIni=0x81A398, pal=0x18D36, n_vde=0x18D34, n_vdb=0x18D32,
                   gpuload=0x81A450, gpurun=0x81A4F0, gpuwait=0x81A50E)
    address = 0x81A526
    for _, label, size in GPU:
        symbols[label] = address
        address += 8 + (size & ~3)

    # ALLSYNT.DEF is absent. YAK.S already declares its sound entry points.
    yak = read("yak.s").replace(".include\t'allsynt.def'", "")
    yak = yak.replace(".text", " org $802000").replace(".data", " org $4000")
    yak = yak.replace(".bss", " org $efa8")
    yak = yak.replace('.include "digits.s"', 'digits_start:\n org $815a46')
    yak = yak.replace('.include "obj2d.dat"', 'objects_start:\n org $8197fa\nobjects_end:')
    externs = "".join(f"{key} equ ${value:x}\n" for key, value in symbols.items())
    target("main", externs + "JOYIN equ $f14000\nJOYOUT equ $f14000\n" + yak + """
 writebin "yak.bin",$802000,digits_start-$802000
 writebin "tables.bin",sines,objects_start-sines
 writebin "fonts.bin",objects_end,romend+4-objects_end
""")
    for name, _, _ in GPU:
        target(name, gpu_source(name, read(name + ".gas")), gpu=True)

    # Separate link units. The loader's .dat records are checked individually below.
    loader = read("yakgpu.s").split("fastvector:")[0]
    target("loader", " org $81a450\nlastloaded equ $efa0\n" + loader +
           '\nloader_end:\n writebin "loader.bin",$81a450,loader_end-$81a450\n')
    video = read("vidinit.s").replace(".bss", " .phrase\nvideo_end:\n org $18d30")
    target("video", " org $81a398\n" + video +
           '\n writebin "video.bin",$81a398,video_end-$81a398\n')

    write("gazm.toml", "\n".join(targets))


def verify(out, rom):
    def match(name, offset, data):
        expected = rom[offset:offset + len(data)]
        if expected != data:
            first = next((i for i, (a, b) in enumerate(zip(expected, data)) if a != b),
                         len(expected))
            raise SystemExit(f"{name} mismatch at ROM offset {offset + first:#x}")

    for name, (start, end) in SECTIONS.items():
        data = (out / (name + ".bin")).read_bytes()
        if len(data) != end - start:
            raise SystemExit(f"{name} expected {end - start} bytes, got {len(data)}")
        match(name, start, data)

    pos = SECTIONS["loader"][1]
    for name, _, size in GPU:
        data = (out / (name + ".bin")).read_bytes()
        # Original packer declares the full size but stores only whole longwords.
        stored = size & ~3
        if len(data) != size or data[stored:] != b"\xe4\x00" * ((size - stored) // 2):
            raise SystemExit(f"{name} unexpected length or trailing JRISC NOP")
        record = struct.pack(">II", 0xF03000, size) + data[:stored]
        match(name, pos, record)
        pos += len(record)
    total = sum(end - start for start, end in SECTIONS.values()) + pos - SECTIONS["loader"][1]
    print(f"T2K verified {total:,} ROM bytes across 3 M68000 and 9 JRISC targets")
    print("Excluded DIGITS.S and OBJ2D.DAT (5,808 bytes missing from archive)")


def benchmark(out, rom, binaries, runs):
    """Time fresh processes after preparing the fixture, checking outputs outside timing."""
    import os
    import random
    import statistics
    import time

    modes = [(label, action) for label in binaries for action in ("check", "build")]
    times = {mode: [] for mode in modes}
    rng = random.Random(728)
    # Change directory once so the launcher doesn't repeat that work for every sample.
    previous = Path.cwd()
    try:
        os.chdir(out)
        for i in range(5 + runs):
            rng.shuffle(modes)
            for label, action in modes:
                command = [binaries[label], action]
                start = time.perf_counter_ns()
                result = subprocess.run(command, capture_output=True, close_fds=False)
                elapsed = time.perf_counter_ns() - start
                if result.returncode:
                    raise SystemExit(result.stderr.decode(errors="replace"))
                if i >= 5:
                    times[label, action].append(elapsed / 1e6)
                if action == "build" and i == runs + 4:
                    verify(out, rom)
    finally:
        os.chdir(previous)
    for label, action in times:
        median = statistics.median(times[label, action])
        print(f"{label} {action} median {median:.3f} ms ({runs} runs)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("sdk_inc", type=Path)
    parser.add_argument("rom", type=Path)
    parser.add_argument("--gazm", type=Path, default=Path("target/release/gazm"))
    parser.add_argument("--baseline", type=Path, help="also verify and benchmark an older Gazm")
    parser.add_argument("--runs", type=int, help="measure check and build after five warmups")
    args = parser.parse_args()
    if args.runs is not None and args.runs < 1:
        parser.error("--runs must be positive")
    binaries = {"current": args.gazm.resolve()}
    if args.baseline:
        binaries["baseline"] = args.baseline.resolve()
    rom = args.rom.read_bytes()
    with tempfile.TemporaryDirectory(prefix="gazm-t2k-") as tmp:
        out = Path(tmp)
        prepare(args.source, args.sdk_inc, out)
        for label, binary in binaries.items():
            print(f"Validating {label} ({binary})", flush=True)
            for output in out.glob("*.bin"):
                output.unlink()
            subprocess.run([binary, "build"], cwd=out, check=True)
            verify(out, rom)
        if args.runs:
            benchmark(out, rom, binaries, args.runs)


if __name__ == "__main__":
    main()
