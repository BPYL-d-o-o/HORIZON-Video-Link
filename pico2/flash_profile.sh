#!/bin/sh
# Build the Pico 2 + Core2021-HF (board 7) firmware for one radio profile, flash both boards and restart the Luckfox
# transmitter service.
#
#   sh pico2/flash_profile.sh MOD FREQ_HZ [KBPS CR]        e.g.
#   sh pico2/flash_profile.sh lora 868000000
#   sh pico2/flash_profile.sh flrc 868000000 520 6
#   sh pico2/flash_profile.sh flrc 2440000000 2600 9
#
# FLASH_VIA selects how the boards are flashed:
#   luckfox (default)  over SWD from the Luckfox each Pico 2 is wired to (Luckfox header pin 15 SWCLK, 14 SWDIO,
#                      21 GND), with OpenOCD built with the rockchipgpio driver (github.com/ipmgroup/openocd, branch
#                      luckfox-rv1106gpio) installed on the Luckfox in LF_OCD (its install prefix).
#                      Required: TX_HOST, RX_HOST (ssh names or user@address), LF_OCD.
#   probe              over the debug probes on this computer. Required: TX_PROBE, RX_PROBE (CMSIS-DAP serial
#                      numbers, e.g. from `lsusb -v` or /dev/serial/by-id).
#   e.g.  TX_HOST=root@172.32.0.93 RX_HOST=root@172.32.0.94 LF_OCD=/oem/usr/openocd sh pico2/flash_profile.sh ...
#         FLASH_VIA=probe TX_PROBE=E66... RX_PROBE=E66... sh pico2/flash_profile.sh ...
# Each profile builds in its own directory (BUILD_ROOT/<profile>). LUCKFOX is the transmitter Luckfox whose service is
# restarted afterwards (default TX_HOST; "" = do not restart). Needs PICO_SDK_PATH and arm-none-eabi-gcc in PATH.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
src=$(dirname "$here")/radio_firmware
mod=${1:?MOD: lora | flrc}
freq=${2:?FREQ_HZ}
kbps=${3:-520}
cr=${4:-6}
FLASH_VIA=${FLASH_VIA:-luckfox}
need() {  # variable names that must be set for this FLASH_VIA
    miss=
    for v in "$@"; do eval "[ -n \"\${$v:-}\" ]" || miss="$miss $v"; done
    [ -z "$miss" ] || { echo "FATAL FLASH_VIA=$FLASH_VIA needs:$miss (see the header of $0)"; exit 2; }
}
OO=${OO:-$HOME/.pico-sdk/openocd/0.12.0+dev}
case "$mod" in
lora) prof="lora-$freq"; tx=pico2_tx; rx=pico2_rx ;;
flrc) prof="flrc$kbps-cr$cr-$freq"; tx=pico2_tx_flrc; rx=pico2_rx_flrc ;;
*) echo "MOD: lora | flrc"; exit 2 ;;
esac
case "$FLASH_VIA" in
luckfox) need TX_HOST RX_HOST LF_OCD ;;
probe) need TX_PROBE RX_PROBE ;;
*) echo "FLASH_VIA: luckfox | probe"; exit 2 ;;
esac
LUCKFOX=${LUCKFOX-${TX_HOST:-}}
build=${BUILD_ROOT:-$here/build}/$prof
cmake -S "$src" -B "$build" -DPICO_BOARD=pico2 -DHZ_FREQ_HZ="$freq" -DHZ_FLRC_KBPS="$kbps" -DHZ_FLRC_CR="$cr" >/dev/null
cmake --build "$build" -j"$(nproc)" --target "$tx" "$rx" >"$build/build.log" 2>&1 || { tail -20 "$build/build.log"; exit 1; }
echo "$prof: built $tx $rx"

# Full chip reset after programming (as tools/pico2/flash.sh in mLRS: a bare reset can leave core 1 parked):
# PSM WDSEL = everything but the oscillators, then the watchdog trigger.
reset_cmds='write_memory 0x40018008 32 0x01fffff3; write_memory 0x400d8000 32 0x80000000'

flash_probe() {   # probe elf
    export LD_LIBRARY_PATH=${OCD_LIBS:-$HOME/.local/lib/ocd}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
    timeout 90 "$OO/openocd" -s "$OO/scripts" -f interface/cmsis-dap.cfg -c "adapter serial $1; adapter speed 5000" \
        -f target/rp2350.cfg -c "program $2 verify; shutdown" 2>&1 | grep -E "Verified|Error" || true
    timeout 30 "$OO/openocd" -s "$OO/scripts" -f interface/cmsis-dap.cfg -c "adapter serial $1; adapter speed 5000" \
        -c "set USE_CORE 0" -f target/rp2350.cfg -c "init; $reset_cmds; shutdown" >/dev/null 2>&1
}

flash_luckfox() {   # host elf
    scp -q -o BatchMode=yes "$2" "$1:/tmp/hz_flash.elf"
    ssh -o BatchMode=yes "$1" "cd $LF_OCD && ./bin/openocd -s share/openocd/scripts -c 'set USE_CORE 0' \
        -f board/luckfox/pico-mini-rp2350.cfg -c 'adapter speed 4000' \
        -c 'program /tmp/hz_flash.elf verify' -c '$reset_cmds' -c shutdown 2>&1 | grep -E 'Verified|Error'; \
        rm -f /tmp/hz_flash.elf" || true
}

flash_one() {   # role target elf
    if [ "$FLASH_VIA" = luckfox ]; then
        [ "$1" = tx ] && where=$TX_HOST || where=$RX_HOST
        out=$(flash_luckfox "$where" "$3")
    else
        [ "$1" = tx ] && where=$TX_PROBE || where=$RX_PROBE
        out=$(flash_probe "$where" "$3")
    fi
    echo "$prof: $1 $2 via $FLASH_VIA ($where) $out"
    case "$out" in *"Verified OK"*) ;; *) echo "RESULT FAIL $prof: $1 not verified"; exit 1 ;; esac
}
flash_one tx "$tx" "$build/$tx.elf"
flash_one rx "$rx" "$build/$rx.elf"
[ -z "$LUCKFOX" ] || ssh -o BatchMode=yes "$LUCKFOX" 'sh /userdata/horizon_vtx/service.sh restart' >/dev/null
echo "RESULT PASS $prof"
