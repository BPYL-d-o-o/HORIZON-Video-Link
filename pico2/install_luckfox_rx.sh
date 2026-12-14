#!/bin/sh
# Installs the Horizon ground receiver service on a Luckfox Pico wired by SPI to a Pico 2 + Core2021-HF receiver
# (radio_firmware board 8, target pico2_rx or pico2_rx_flrc, flashed separately from the computer).
#
#   sh pico2/install_luckfox_rx.sh [ssh-host]          default host: luckfox-a (~/.ssh/config)
#   sh pico2/install_luckfox_rx.sh [ssh-host] remove   stop it, remove the autostart (files in /userdata stay)
#
# Changes on the board:
#   /userdata/horizon_rx/{hz_rx,service.sh}   the receiver (static armv7 musl build) and its keep-alive service
#   /userdata/horizon_rx/horizon_rx.conf      settings (HZ_RX_ARGS: SPI, RTP destinations); kept if it exists
#   /etc/init.d/S99horizon_rx                 autostart
# /userdata has ~0.9 MB: hz_rx is built size-optimised and stripped (~0.6 MB).
# Before: /etc/luckfox.cfg with SPI0_M0 on (/dev/spidev0.0), rustup target armv7-unknown-linux-musleabihf.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(dirname "$here")
host=${1:-luckfox-a}
dir=/userdata/horizon_rx
on() { ssh -o BatchMode=yes "$host" "$@"; }

if [ "${2:-}" = remove ]; then
    on "sh $dir/service.sh stop; rm -f /etc/init.d/S99horizon_rx; sync"
    echo "RESULT PASS removed"; exit 0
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
if ! on "test -f $dir/horizon_rx.conf"; then
    scp -q "$here/horizon_rx.conf" "$host:$dir/horizon_rx.conf"
fi
on "sync; sh $dir/service.sh start"
sleep 8
on "sh $dir/service.sh status; sh $dir/service.sh log 4"
on "pidof hz_rx >/dev/null" && echo "RESULT PASS" || { echo "RESULT FAIL hz_rx not running"; exit 1; }
