#!/bin/sh
# Keep each game in its own sibling checkout. No downloads or installs.
set -eu
cd "$(dirname "$0")/.."
root=$(pwd)
cargo build --release --locked -p gazm
gazm=${CARGO_TARGET_DIR:-"$root/target"}/release/gazm
case $gazm in /*) ;; *) gazm="$root/$gazm" ;; esac
(
    cd ../defender
    "$gazm" build
    python3 gasmsrc/verify.py
)
(
    cd ../robotron
    "$gazm" build
    i=1
    for chip in 1 2 3 4 5 6 7 8 9 a b c; do
        cmp "orig/all_roms/robotron.sb$chip" "roms/$(printf '%02d' "$i")"
        i=$((i + 1))
    done
    cmp orig/all_roms/robotron.snd roms/robotron.snd
    echo "Robotron verified all 13 images"
)
