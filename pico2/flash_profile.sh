#!/bin/sh
# Build the Pico 2 + Core2021-HF (board 7) firmware for one radio profile, flash both boards over their debug probes
# and restart the Luckfox transmitter service.
#
#   sh pico2/flash_profile.sh MOD FREQ_HZ [KBPS CR]        e.g.
#   sh pico2/flash_profile.sh lora 868000000
#   sh pico2/flash_profile.sh flrc 868000000 520 6
#   sh pico2/flash_profile.sh flrc 2440000000 2600 9
#
# Each profile builds in its own directory (BUILD_ROOT/<profile>). Probes: TX_PROBE / RX_PROBE (the bench defaults),
# Luckfox: LUCKFOX (ssh host, default luckfox-b; "" = do not restart). Needs PICO_SDK_PATH and arm-none-eabi-gcc in PATH.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
src=$(dirname "$here")/radio_firmware
mod=${1:?MOD: lora | flrc}
freq=${2:?FREQ_HZ}
kbps=${3:-520}
cr=${4:-6}
TX_PROBE=${TX_PROBE:-E6647C7403571D2C}
RX_PROBE=${RX_PROBE:-E660B440072C1A2A}
LUCKFOX=${LUCKFOX-luckfox-b}
OO=${OO:-$HOME/.pico-sdk/openocd/0.12.0+dev}
export LD_LIBRARY_PATH=${OCD_LIBS:-$HOME/.local/lib/ocd}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
case "$mod" in
lora) prof="lora-$freq"; tx=pico2_tx; rx=pico2_rx ;;
flrc) prof="flrc$kbps-cr$cr-$freq"; tx=pico2_tx_flrc; rx=pico2_rx_flrc ;;
*) echo "MOD: lora | flrc"; exit 2 ;;
esac
build=${BUILD_ROOT:-$here/build}/$prof
cmake -S "$src" -B "$build" -DPICO_BOARD=pico2 -DHZ_FREQ_HZ="$freq" -DHZ_FLRC_KBPS="$kbps" -DHZ_FLRC_CR="$cr" >/dev/null
cmake --build "$build" -j"$(nproc)" --target "$tx" "$rx" >"$build/build.log" 2>&1 || { tail -20 "$build/build.log"; exit 1; }
echo "$prof: built $tx $rx"

flash() {   # probe elf
    timeout 90 "$OO/openocd" -s "$OO/scripts" -f interface/cmsis-dap.cfg -c "adapter serial $1; adapter speed 5000" \
        -f target/rp2350.cfg -c "program $2 verify; shutdown" 2>&1 | grep -E "Verified|Error" || true
    # full chip reset (as tools/pico2/flash.sh in mLRS: a bare reset can leave core 1 parked)
    timeout 30 "$OO/openocd" -s "$OO/scripts" -f interface/cmsis-dap.cfg -c "adapter serial $1; adapter speed 5000" \
        -c "set USE_CORE 0" -f target/rp2350.cfg \
        -c "init; write_memory 0x40018008 32 0x01fffff3; write_memory 0x400d8000 32 0x80000000; shutdown" >/dev/null 2>&1
}
echo "$prof: tx $(flash "$TX_PROBE" "$build/$tx.elf")"
echo "$prof: rx $(flash "$RX_PROBE" "$build/$rx.elf")"
[ -z "$LUCKFOX" ] || ssh -o BatchMode=yes "$LUCKFOX" 'sh /userdata/horizon_vtx/service.sh restart' >/dev/null
echo "RESULT PASS $prof"
