#!/bin/sh
# Builds everything the micro-VTx and micro-VRx need from this source tree (Linux):
#   micro-VTx/build/micro_vtx.elf/.bin/.uf2   RP2354A firmware of the micro-VTx (radio_firmware/src, HZ_BOARD 5)
#   micro-VRx/build/micro_vrx.uf2/.elf/.bin   RP2354A firmware of the micro-VRx (radio_firmware/src, HZ_BOARD 6)
#   transmitter/build/hz_vtx (+ rp2354_spi_update, spi_speed_test)   the Luckfox transmitter, with its host tests
#
#   sh micro-VTx/build_all.sh
#
# Needs PICO_SDK_PATH (pico-sdk 2.x), cmake, ninja, arm-none-eabi-gcc; LUCKFOX_SDK (default ~/luckfox-sdk) and Rockit /
# rkaiq from the board in transmitter/build/targetlib (sh luckfox_image/install.sh --pull-libs, then move the two .so
# files from luckfox_image/build/targetlib if they land there). When the SDK's x86-64 gcc cannot run here, hz_vtx is
# built with micro-VTx/tools/rk-clang.sh (clang + lld). HZ_FW_GIT / HZ_GIT: version stamped in (default "unknown").
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(dirname "$here")
: "${PICO_SDK_PATH:?set PICO_SDK_PATH}"
export PICO_SDK_PATH LUCKFOX_SDK="${LUCKFOX_SDK:-$HOME/luckfox-sdk}"
for p in micro-VTx micro-VRx; do
    echo "EVENT firmware $p"
    cmake -S "$repo/$p" -B "$repo/$p/build" -G Ninja -DCMAKE_BUILD_TYPE=Release >/dev/null
    ninja -C "$repo/$p/build" >/dev/null
done
echo "EVENT hz_vtx"
gcc=$LUCKFOX_SDK/tools/linux/toolchain/arm-rockchip830-linux-uclibcgnueabihf/bin/arm-rockchip830-linux-uclibcgnueabihf-gcc
if [ -z "${RK_CC:-}" ] && ! "$gcc" --version >/dev/null 2>&1; then
    export RK_CC="$here/tools/rk-clang.sh"
    echo "  (the SDK's gcc does not run on this host: clang + lld via $RK_CC)"
fi
HZ_GIT=${HZ_GIT:-unknown} sh "$repo/transmitter/build_luckfox.sh" | tail -1
ls -l "$repo/micro-VTx/build/micro_vtx.elf" "$repo/micro-VRx/build/micro_vrx.uf2" "$repo/transmitter/build/hz_vtx"
echo "RESULT PASS"
