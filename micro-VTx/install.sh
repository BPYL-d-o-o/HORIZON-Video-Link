#!/bin/sh
# Installs the Horizon transmitter on a micro-VTx (Luckfox Pico Mini / RV1103 + RP2354A + LR2021) over adb, from this
# source tree: hz_vtx (transmitter/), the RP2354A firmware (micro-VTx build, target micro_vtx) and the Luckfox service
# scripts of luckfox_image/, unchanged. The board keeps its stock Luckfox Buildroot system (SPI NAND, no microSD image).
#
#   sh micro-VTx/install.sh                 build check, install, flash the RP2354A over SWD, start, verify
#   sh micro-VTx/install.sh flash           flash the RP2354A again (SWD) and restart the transmitter
#   sh micro-VTx/install.sh status          what runs on the board (service, RP2354A identity)
#   ADB_SERIAL=<serial> to pick one of several boards.
#
# Before: build the firmware (micro-VTx/CMakeLists.txt) and hz_vtx (transmitter/build_luckfox.sh; on a host that cannot
# run the SDK's x86-64 gcc: RK_CC=micro-VTx/tools/rk-clang.sh). micro-VTx/build_all.sh does both.
#
# What it changes on the board:
#   - /etc/luckfox.cfg: SPI0_M0 on (the host link, /dev/spidev0.0) and I2C3_M1 off (its pins are SWCLK / SWDIO), applied
#     with luckfox-config; only when that is not already so (the stock file is kept as /etc/luckfox.cfg.pre-micro-vtx);
#   - another Horizon transmitter stack started by /etc/init.d/S99horizon is stopped and its init script renamed to
#     /etc/init.d/off.S99horizon (rcS only runs S??*): `mv /etc/init.d/off.S99horizon /etc/init.d/S99horizon` undoes it;
#   - an existing /userdata/horizon_vtx that this installer did not write is renamed to /userdata/horizon_vtx.prev;
#   - /usr/share/horizon (programs, firmware), /etc/init.d/S99horizon_vtx (autostart), /userdata/horizon_vtx (service,
#     settings: horizon_vtx.conf is kept if it is ours);
#   - OpenOCD for the SWD flash: OPENOCD=<dir with bin/openocd and share/openocd/scripts> (as luckfox_image/
#     build_image.sh) is copied to the board; without it an OpenOCD already on the board in /opt/openocd (openocd +
#     tcl/target/rp2350.cfg) is used. Needs the Raspberry Pi OpenOCD (RP2350 support) built for armhf with linuxgpiod.
#   - before the first SWD flash, the RP2354A's whole flash (2 MB) is read and saved on this computer in
#     BACKUP_DIR (default ~/micro-vtx-backup), outside the source tree.
# SWD: RV1103 GPIO1_D2 = SWCLK, GPIO1_D3 = SWDIO (gpiochip1 lines 26 / 27), as luckfox_image/rp2354_update.sh.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(dirname "$here")
A="adb ${ADB_SERIAL:+-s $ADB_SERIAL}"
share=/usr/share/horizon
dir=/userdata/horizon_vtx
elf=$here/build/micro_vtx.elf
bin=$here/build/micro_vtx.bin
vtx=$repo/transmitter/build/hz_vtx
backup=${BACKUP_DIR:-$HOME/micro-vtx-backup}
fail() { echo "FATAL $*"; echo "RESULT FAIL"; exit 1; }
sh_b() { $A shell "$1" | tr -d '\r'; }   # a command on the board, its output without CRs

$A get-state >/dev/null 2>&1 || fail "no Luckfox on adb (adb devices)"
model=$(sh_b 'tr -d "\000" </proc/device-tree/model')
case "$model" in *Luckfox*) ;; *) fail "the adb device is not a Luckfox ($model)" ;; esac

status() {
    sh_b "[ -f $dir/service.sh ] && sh $dir/service.sh status; [ -f $dir/service.sh ] && sh $dir/service.sh id"
}

wait_id() {   # until hz_vtx has identified the RP2354A (/run/hz_vtx.id), at most $1 s
    n=0
    while [ "$n" -lt "$1" ]; do
        id=$(sh_b "cat /run/hz_vtx.id 2>/dev/null")
        case "$id" in *rp2350_board=*) break ;; esac
        sleep 1; n=$((n + 1))
    done
    echo "$id" | sed 's/^/  /'
    case "$id" in *rp2350_board=micro-vtx*) return 0 ;; esac
    return 1
}

flash() {   # SWD only (the SPI update needs firmware that already speaks this tree's host protocol)
    sh_b "cp $share/rp2354.elf /tmp/micro_vtx_swd.elf"   # no .bin beside it: rp2354_update.sh then goes straight to SWD
    out=$(sh_b "sh $share/rp2354_update.sh flash /tmp/micro_vtx_swd.elf 2>&1; rm -f /tmp/micro_vtx_swd.elf")
    echo "$out" | sed 's/^/  /'
    echo "$out" | grep -q '^RESULT PASS' || fail "RP2354A flash"
}

case "${1:-install}" in
status) status; exit 0 ;;
flash)
    sh_b "test -f $share/rp2354_update.sh && test -f $dir/service.sh && echo ok" | grep -q ok ||
        fail "not installed yet: sh micro-VTx/install.sh"
    want=$(md5sum <"$elf" | cut -d' ' -f1)
    $A push "$elf" "$share/rp2354.elf" >/dev/null && $A push "$bin" "$share/rp2354.bin" >/dev/null
    [ "$(sh_b "md5sum <$share/rp2354.elf" | cut -d' ' -f1)" = "$want" ] || fail "firmware copy on the board differs"
    echo "EVENT flashing the RP2354A over SWD"
    flash
    wait_id 30 || fail "the RP2354A does not identify as micro-vtx after flashing"
    echo "RESULT PASS"; exit 0 ;;
install) ;;
*) echo "usage: $0 [install|flash|status]" >&2; exit 2 ;;
esac

for f in "$elf" "$bin" "$vtx" "$repo/transmitter/build/rp2354_spi_update" "$repo/transmitter/build/spi_speed_test"; do
    test -f "$f" || fail "missing $f (sh micro-VTx/build_all.sh)"
done

# 1. other transmitter software on the board: stopped, autostart off (reversible); ours stopped too (restarted below)
sh_b "[ -f $dir/.micro-vtx ] && [ -f $dir/service.sh ] && sh $dir/service.sh stop >/dev/null 2>&1; true" >/dev/null
if [ "$(sh_b '[ -f /etc/init.d/S99horizon ] && echo yes')" = yes ]; then
    echo "EVENT another transmitter stack (/etc/init.d/S99horizon): stopping it, autostart off (off.S99horizon)"
    sh_b "/etc/init.d/S99horizon stop >/dev/null 2>&1; mv /etc/init.d/S99horizon /etc/init.d/off.S99horizon; sync"
    n=0
    # until no program holds the radio controller's SPI device open any more
    while [ "$(sh_b 'ls -l /proc/[0-9]*/fd 2>/dev/null | grep -c spidev0.0')" != 0 ]; do
        n=$((n + 1)); [ "$n" -lt 20 ] || fail "the other transmitter stack does not stop (reboot the board and run this again)"
        sleep 1
    done
fi
if [ "$(sh_b "[ -d $dir ] && [ ! -f $dir/.micro-vtx ] && echo foreign")" = foreign ]; then
    echo "EVENT $dir is not from this installer: renamed to $dir.prev"
    sh_b "[ -f $dir/service.sh ] && sh $dir/service.sh stop >/dev/null 2>&1; rm -rf $dir.prev; mv $dir $dir.prev; sync"
fi

# 1b. SPI0 (M0) for the host link, I2C3 (M1) off (its pins GPIO1_D2 / D3 are SWCLK / SWDIO). The stock Luckfox image
# has SPI0 off. luckfox-config applies /etc/luckfox.cfg as a runtime device-tree overlay, again at every boot
# (/etc/init.d/S99luckfoxconfigload); the stock file is kept as /etc/luckfox.cfg.pre-micro-vtx.
cfg=/etc/luckfox.cfg
if [ "$(sh_b "[ -c /dev/spidev0.0 ] && ! grep -q '^I2C3_M1_STATUS=1' $cfg 2>/dev/null && echo ok")" != ok ]; then
    echo "EVENT $cfg: SPI0_M0 on (CS0, MISO, 14.2 MHz), I2C3_M1 off; luckfox-config load"
    sh_b "[ -f $cfg.pre-micro-vtx ] || cp $cfg $cfg.pre-micro-vtx 2>/dev/null || touch $cfg.pre-micro-vtx
          sed -i -e '/^SPI0_M0_STATUS=/d' -e '/^SPI0_M0_CS_ENABLE=/d' -e '/^SPI0_M0_MISO_ENABLE=/d' \
                 -e '/^SPI0_M0_SPEED=/d' -e '/^I2C3_M1_STATUS=/d' $cfg 2>/dev/null
          printf 'SPI0_M0_STATUS=1\nSPI0_M0_CS_ENABLE=1\nSPI0_M0_MISO_ENABLE=1\nSPI0_M0_SPEED=14200000\nI2C3_M1_STATUS=0\n' >>$cfg
          sync; luckfox-config load >/dev/null 2>&1" >/dev/null
    n=0
    until [ "$(sh_b '[ -c /dev/spidev0.0 ] && echo ok')" = ok ]; do
        n=$((n + 1)); [ "$n" -lt 10 ] || fail "/dev/spidev0.0 did not appear after luckfox-config load (reboot the board and run this again)"
        sleep 1
    done
fi

# 2. programs and firmware into /usr/share/horizon
echo "EVENT installing into $share"
sh_b "mkdir -p $share $dir && touch $dir/.micro-vtx"
for f in "$vtx" "$repo/transmitter/build/rp2354_spi_update" "$repo/transmitter/build/spi_speed_test" \
         "$repo/luckfox_image/service.sh" "$repo/luckfox_image/rp2354_update.sh" "$repo/luckfox_image/horizon_vtx.conf"; do
    $A push "$f" "$share/$(basename "$f")" >/dev/null
done
$A push "$elf" "$share/rp2354.elf" >/dev/null
$A push "$bin" "$share/rp2354.bin" >/dev/null
$A push "$repo/luckfox_image/S99horizon_vtx" /etc/init.d/S99horizon_vtx >/dev/null
sh_b "chmod 755 $share/hz_vtx $share/rp2354_spi_update $share/spi_speed_test $share/service.sh $share/rp2354_update.sh /etc/init.d/S99horizon_vtx"
want=$(md5sum <"$elf" | cut -d' ' -f1)
[ "$(sh_b "md5sum <$share/rp2354.elf" | cut -d' ' -f1)" = "$want" ] || fail "firmware copy on the board differs"
[ "$(sh_b "md5sum <$share/hz_vtx" | cut -d' ' -f1)" = "$(md5sum <"$vtx" | cut -d' ' -f1)" ] || fail "hz_vtx copy on the board differs"
sh_b "printf 'image=micro-vtx\nhz_vtx=%s\nrp2354=%s\n' \"\$($share/hz_vtx --version 2>/dev/null | sed -n 's/.*git=\([^ ]*\).*/\1/p')\" $want >$share/VERSION"

# 3. OpenOCD for the SWD flash
if [ "$(sh_b "[ -x $share/openocd/openocd ] && [ -f $share/openocd/scripts/target/rp2350.cfg ] && echo ok")" != ok ]; then
    sh_b "rm -rf $share/openocd; mkdir -p $share/openocd"
    if [ -n "${OPENOCD:-}" ]; then
        test -x "$OPENOCD/bin/openocd" && test -f "$OPENOCD/share/openocd/scripts/target/rp2350.cfg" ||
            fail "OPENOCD=$OPENOCD: needs bin/openocd and share/openocd/scripts/target/rp2350.cfg"
        echo "EVENT OpenOCD from $OPENOCD"
        $A push "$OPENOCD/bin/openocd" "$share/openocd/openocd" >/dev/null
        $A push "$OPENOCD/share/openocd/scripts" "$share/openocd/scripts" >/dev/null
        sh_b "chmod 755 $share/openocd/openocd"
    elif [ "$(sh_b '[ -x /opt/openocd/openocd ] && [ -f /opt/openocd/tcl/target/rp2350.cfg ] && echo ok')" = ok ]; then
        echo "EVENT OpenOCD: the one on the board in /opt/openocd"
        sh_b "ln -s /opt/openocd/openocd $share/openocd/openocd && ln -s /opt/openocd/tcl $share/openocd/scripts"
    else
        fail "no OpenOCD for the SWD flash: set OPENOCD (see the top of this script)"
    fi
fi
# the service into $dir now: the flash below stops and starts it
sh_b "/etc/init.d/S99horizon_vtx install && sync"

# 4. back up the RP2354A's flash (once per chip), then flash it over SWD
ocd="cd /tmp && $share/openocd/openocd -s $share/openocd/scripts -c 'adapter driver linuxgpiod; adapter gpio swclk 26 -chip 1; adapter gpio swdio 27 -chip 1; transport select swd; adapter speed 1000; reset_config none' -f target/rp2350.cfg"
mkdir -p "$backup"
if ! ls "$backup"/rp2354_*.bin >/dev/null 2>&1; then
    # in 256 KB parts, each pulled and deleted before the next: /tmp is RAM, and the RV1103 has ~33 MB in all (OpenOCD
    # dumping 2 MB at once was killed by the OOM killer)
    echo "EVENT backing up the RP2354A flash (2 MB over SWD, in 8 parts) to $backup"
    tmpb=$(mktemp -d)
    i=0
    while [ "$i" -lt 8 ]; do
        addr=$(printf '0x%08x' $((0x10000000 + i * 0x40000)))
        sh_b "$ocd -c 'init; halt; dump_image /tmp/rp2354_part.bin $addr 0x40000; shutdown' >/tmp/ocd.log 2>&1"
        [ "$(sh_b "wc -c </tmp/rp2354_part.bin 2>/dev/null")" = 262144 ] ||
            { sh_b "tail -5 /tmp/ocd.log"; fail "RP2354A flash backup failed at $addr"; }
        $A pull /tmp/rp2354_part.bin "$tmpb/part$i" >/dev/null
        sh_b "rm -f /tmp/rp2354_part.bin /tmp/ocd.log"
        i=$((i + 1))
    done
    sh_b "$ocd -c 'init; reset run; shutdown' >/dev/null 2>&1"
    f=$backup/rp2354_$(date +%Y%m%d_%H%M%S).bin
    cat "$tmpb/part0" "$tmpb/part1" "$tmpb/part2" "$tmpb/part3" "$tmpb/part4" "$tmpb/part5" "$tmpb/part6" "$tmpb/part7" >"$f"
    rm -rf "$tmpb"
    [ "$(wc -c <"$f")" = 2097152 ] || fail "RP2354A flash backup incomplete"
    echo "  saved $f"
fi
if [ "$(sh_b "cat $dir/rp2354.flashed 2>/dev/null")" = "$want" ]; then
    echo "EVENT the RP2354A already runs this firmware ($want): not flashed"
    sh_b "sh $dir/service.sh restart" | sed 's/^/  /'
else
    echo "EVENT flashing the RP2354A over SWD"
    flash
fi

# 5. running (rp2354_update.sh flash started it; at every boot /etc/init.d/S99horizon_vtx starts it)
sh_b "sh $dir/service.sh status" | sed 's/^/  /'
echo "EVENT waiting for hz_vtx to identify the RP2354A"
wait_id 40 || fail "hz_vtx does not see a micro-vtx RP2354A (sh $dir/service.sh log on the board)"
echo "RESULT PASS"
