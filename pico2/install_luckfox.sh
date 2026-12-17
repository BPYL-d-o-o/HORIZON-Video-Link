#!/bin/sh
# Installs the Horizon transmitter service on a Luckfox Pico Mini whose radio controller is a Pico 2 + Core2021-HF
# (radio_firmware board 7, target pico2_tx, flashed separately from the computer).
#
#   sh pico2/install_luckfox.sh HOST         HOST: ssh name or root@address of the Luckfox
#   sh pico2/install_luckfox.sh HOST remove  stop it, remove the autostart (files in /userdata stay)
#
# Changes on the board:
#   /userdata/horizon_vtx/{hz_vtx,service.sh}       the transmitter and its keep-alive service (luckfox_image/)
#   /userdata/horizon_vtx/horizon_vtx.conf          settings (HZ_ARGS); kept if it already exists
#   /etc/init.d/S99horizon_vtx                       autostart (pico2/S99horizon_vtx: starts the service only)
# rkipc (the stock camera app, S21appinit) still starts at boot; service.sh stops it before it takes the camera.
# Before: hz_vtx built (LUCKFOX_SDK=... sh transmitter/build_luckfox.sh), /etc/luckfox.cfg with SPI0_M0 on.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(dirname "$here")
host=${1:?usage: sh $0 HOST [remove]  (HOST: ssh name or root@address of the Luckfox)}
dir=/userdata/horizon_vtx
vtx=$repo/transmitter/build/hz_vtx
on() { ssh -o BatchMode=yes "$host" "$@"; }

if [ "${2:-}" = remove ]; then
    on "sh $dir/service.sh stop; rm -f /etc/init.d/S99horizon_vtx; sync"
    echo "RESULT PASS removed"; exit 0
fi
test -x "$vtx" || { echo "FATAL no $vtx (transmitter/build_luckfox.sh)"; exit 1; }
on 'test -c /dev/spidev0.0' || { echo "FATAL /dev/spidev0.0 missing: SPI0_M0_STATUS=1 in /etc/luckfox.cfg"; exit 1; }

on "mkdir -p $dir; [ -f $dir/service.sh ] && sh $dir/service.sh stop >/dev/null 2>&1; pidof hz_vtx >/dev/null && killall hz_vtx; true"
scp -q "$vtx" "$host:$dir/hz_vtx.new"
scp -q "$repo/luckfox_image/service.sh" "$host:$dir/service.sh.new"
scp -q "$here/S99horizon_vtx" "$host:/etc/init.d/S99horizon_vtx"
on "cd $dir && mv hz_vtx.new hz_vtx && mv service.sh.new service.sh && chmod 755 hz_vtx service.sh /etc/init.d/S99horizon_vtx"
if ! on "test -f $dir/horizon_vtx.conf"; then
    scp -q "$here/horizon_vtx.conf" "$host:$dir/horizon_vtx.conf"
fi
on "sync; sh $dir/service.sh start"
sleep 12
on "sh $dir/service.sh status; sh $dir/service.sh log 6"
on "pidof hz_vtx >/dev/null" && echo "RESULT PASS" || { echo "RESULT FAIL hz_vtx not running"; exit 1; }
