#!/bin/sh
# Horizon video from the Ground (USB) to QGroundControl / any RTP player on this computer.
#
#   sh linux_receiver/hz_qgc.sh [PORT] [HOST:PORT]     default: the first Horizon receiver, 127.0.0.1:5600
#
# hz_rx (block FEC, the Windows app's engine) sends the H.265 as RTP/UDP itself (--rtp: no re-encoding, no ffmpeg;
# ffmpeg in between added ~35-50 ms on the bench).
# QGroundControl: Application Settings -> Video -> Source "UDP h.265 Video Stream", URL 0.0.0.0:5600.
# HZ_RTP_EXTRA=HOST:PORT sends the same RTP a second time (a second player, measurements).
# Statistics of the link on stderr every 2 s; the receiver lines are logged to $HZ_LOG (default /tmp/hz_rx.log).
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
bin=$here/target/release/hz_rx
test -x "$bin" || cargo build --release --manifest-path "$here/Cargo.toml"
port=${1:-}
dest=${2:-127.0.0.1:5600}
exec "$bin" ${port:+"$port"} --log "${HZ_LOG:-/tmp/hz_rx.log}" --rtp "$dest" ${HZ_RTP_EXTRA:+--rtp "$HZ_RTP_EXTRA"}
