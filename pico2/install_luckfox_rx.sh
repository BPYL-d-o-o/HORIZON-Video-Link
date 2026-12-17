#!/bin/sh
# Installs the Horizon ground receiver service on a Luckfox Pico wired by SPI to a Pico 2 + Core2021-HF receiver
# (radio_firmware board 7, target pico2_rx or pico2_rx_flrc, flashed separately from the computer).
#
#   LUCKFOX_SDK=~/luckfox-pico sh pico2/install_luckfox_rx.sh HOST          HOST: ssh name or root@address
#   sh pico2/install_luckfox_rx.sh HOST remove   stop it, remove the autostart and ECM (files in /userdata stay)
#
# Changes on the board:
#   /userdata/horizon_rx/{hz_rx,service.sh}   the receiver (static armv7 musl build) and its keep-alive service
#   /userdata/horizon_rx/horizon_rx.conf      settings (HZ_RX_ARGS: SPI, RTP destinations); kept if it exists
#   /etc/init.d/S99horizon_rx                 autostart
#   /userdata/horizon_rx/{usb_ecm.sh,usb_f_ecm.ko} + one line in /etc/init.d/S50usbdevice (original kept as
#                                             /userdata/S50usbdevice.orig): USB network as CDC ECM instead of RNDIS,
#                                             with DHCP, so Android (no RNDIS host driver) can take the video too.
#                                             usb_f_ecm.ko is built from LUCKFOX_SDK (luckfox_modules/build_ecm.sh);
#                                             HZ_ECM_KO=path uses a module built before; HZ_ECM=0 keeps RNDIS (PC only)
# /userdata has ~0.9 MB: hz_rx is built size-optimised and stripped (~0.6 MB).
# Before: /etc/luckfox.cfg with SPI0_M0 on (/dev/spidev0.0), rustup target armv7-unknown-linux-musleabihf.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(dirname "$here")
host=${1:?usage: sh $0 HOST [remove]  (HOST: ssh name or root@address of the Luckfox)}
dir=/userdata/horizon_rx
on() { ssh -o BatchMode=yes "$host" "$@"; }

if [ "${2:-}" = remove ]; then
    on "sh $dir/service.sh stop; rm -f /etc/init.d/S99horizon_rx $dir/usb_ecm.sh; [ -f /userdata/S50usbdevice.orig ] && cp /userdata/S50usbdevice.orig /etc/init.d/S50usbdevice; sync"
    echo "RESULT PASS removed"; exit 0
fi
ecm=${HZ_ECM:-1}
if [ "$ecm" = 1 ]; then
    ko=${HZ_ECM_KO:-}
    if [ -z "$ko" ]; then
        [ -n "${LUCKFOX_SDK:-}${KERNEL:-}" ] ||
            { echo "FATAL set LUCKFOX_SDK (to build usb_f_ecm.ko), or HZ_ECM_KO=module, or HZ_ECM=0 (RNDIS, PC only)"; exit 2; }
        ko=$(sh "$here/luckfox_modules/build_ecm.sh" | tail -1)
    fi
    [ -f "$ko" ] || { echo "FATAL no ECM module: $ko"; exit 1; }
fi
build=${HZ_RX_BUILD:-${TMPDIR:-/tmp}/hz_rx_luckfox}
CARGO_PROFILE_RELEASE_STRIP=true CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=true \
CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=rust-lld \
    cargo build -q --release --target armv7-unknown-linux-musleabihf --target-dir "$build" \
    --manifest-path "$repo/linux_receiver/Cargo.toml"
bin=$build/armv7-unknown-linux-musleabihf/release/hz_rx
on 'test -c /dev/spidev0.0' || { echo "FATAL /dev/spidev0.0 missing: SPI0_M0_STATUS=1 in /etc/luckfox.cfg"; exit 1; }

on "mkdir -p $dir; [ -f $dir/service.sh ] && sh $dir/service.sh stop >/dev/null 2>&1; pidof hz_rx >/dev/null && killall hz_rx; rm -f $dir/hz_rx; true"
scp -q "$bin" "$host:$dir/hz_rx"
scp -q "$here/rx_service.sh" "$host:$dir/service.sh"
scp -q "$here/S99horizon_rx" "$host:/etc/init.d/S99horizon_rx"
on "chmod 755 $dir/hz_rx $dir/service.sh /etc/init.d/S99horizon_rx"
if [ "$ecm" = 1 ]; then
scp -q "$here/usb_ecm.sh" "$host:$dir/usb_ecm.sh"
scp -q "$ko" "$host:$dir/usb_f_ecm.ko"
on 'f=/etc/init.d/S50usbdevice; [ -f /userdata/S50usbdevice.orig ] || cp $f /userdata/S50usbdevice.orig
grep -q usb_ecm.sh $f || sed -i "s|^\ttest \$RNDIS_EN = on \&\& syslink_function rndis.gs0|\tif [ -f /userdata/horizon_rx/usb_ecm.sh ]; then . /userdata/horizon_rx/usb_ecm.sh; else test \$RNDIS_EN = on \&\& syslink_function rndis.gs0; fi|" $f
grep -q usb_ecm.sh $f'
fi
if ! on "test -f $dir/horizon_rx.conf"; then
    scp -q "$here/horizon_rx.conf" "$host:$dir/horizon_rx.conf"
fi
on "sync; sh $dir/service.sh start"
sleep 8
on "sh $dir/service.sh status; sh $dir/service.sh log 4"
on "pidof hz_rx >/dev/null" && echo "RESULT PASS" || { echo "RESULT FAIL hz_rx not running"; exit 1; }
