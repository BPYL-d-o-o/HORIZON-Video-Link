#!/bin/sh
# Flashes a micro-VRx (RP2354A + bare LR2021 USB receiver) over USB with micro-VRx/build/micro_vrx.uf2 (or FILE.uf2).
# The board has no BOOTSEL or reset button and no SWD: the running firmware's USB port is the way in. A 1200-baud
# open of its serial port reboots it into the RP2350 boot ROM (BOOTSEL), then picotool loads the image and starts it.
#
#   sh micro-VRx/flash.sh [SERIAL] [FILE.uf2]      SERIAL: the USB serial number (= chip id), if several are plugged in
#
# Needs picotool (with access to the boot ROM's USB device: udev rule or root) and python3-serial. If the board runs
# firmware without a USB serial port, it has to be put into BOOTSEL by hardware (QSPI_SS low at power-up) first.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ser=${1:-}
uf2=${2:-$here/build/micro_vrx.uf2}
test -f "$uf2" || { echo "FATAL no $uf2 (cmake -S micro-VRx -B micro-VRx/build -G Ninja && ninja -C micro-VRx/build)"; exit 1; }
sel=${ser:+--ser $ser}

# 1. into BOOTSEL (unless already there): 1200 baud on the board's serial port
if ! picotool info $sel >/dev/null 2>&1; then
    port=$(python3 - "$ser" <<'EOF'
import sys
import serial.tools.list_ports
want = sys.argv[1].upper()
for p in serial.tools.list_ports.comports():
    if p.vid == 0x2E8A and (not want or (p.serial_number or "").upper() == want):
        print(p.device)
        break
EOF
)
    [ -n "$port" ] || { echo "FATAL no RP2350 serial port${ser:+ with serial $ser} and no board in BOOTSEL"; exit 1; }
    echo "EVENT $port: rebooting into BOOTSEL (1200 baud)"
    python3 -c "import serial,sys,time; s=serial.Serial(sys.argv[1],1200); time.sleep(0.2); s.close()" "$port" || true
    n=0
    until picotool info $sel >/dev/null 2>&1; do
        n=$((n + 1)); [ "$n" -lt 40 ] || { echo "FATAL the board did not come up in BOOTSEL"; exit 1; }
        sleep 0.25
    done
fi

# 2. load, verify, run
echo "EVENT loading $(basename "$uf2")"
# shellcheck disable=SC2086
picotool load -v -x $sel "$uf2" 2>&1 | grep -v '%' | sed 's/^/  /'
echo "RESULT PASS"
