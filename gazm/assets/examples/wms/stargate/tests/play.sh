#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
command -v mame >/dev/null || { echo "Install MAME to run this test" >&2; exit 1; }
if [ -z "${GAZM_TEST_SYMBOLS:-}" ]; then exec gazm test --machine; fi
# MAME logs checksum warnings for homebrew ROMs. Keep the complete log on disk.
mkdir -p build/snap
limit=6
if [ -n "${GAZM_TEST_SCENARIO:-}" ]; then
    read -r key frames < "$GAZM_TEST_SCENARIO"
    [ "$key" = frames ] || exit 1
    limit=$((frames / 60 + 6))
fi
log=build/play.log
if ! SDL_VIDEODRIVER=dummy mame stargate -noreadconfig -rompath roms \
    -skip_gameinfo -bench "$limit" -autoboot_delay 0 -autoboot_script tests/play.lua \
    -cfg_directory build/cfg -nvram_directory build/nvram \
    -snapshot_directory build/snap >"$log" 2>&1; then
    tail -10 "$log" >&2
    exit 1
fi
grep '^SNAP ' "$log" || true
if ! grep '^PASS ' "$log"; then
    grep '^FAIL ' "$log" || tail -10 "$log"
    echo "See $log for details." >&2
    exit 1
fi
