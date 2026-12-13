#!/bin/sh
# Horizon video from the Ground (USB) to QGroundControl / any RTP player on this computer.
#
#   sh linux_receiver/hz_qgc.sh [PORT] [HOST:PORT]     default: the first Horizon receiver, 127.0.0.1:5600
#
# hz_rx (block FEC, the Windows app's engine) -> H.265 Annex-B -> ffmpeg (no re-encoding) -> RTP/UDP.
# QGroundControl: Application Settings -> Video -> Source "UDP h.265 Video Stream", URL 0.0.0.0:5600.
# HZ_RTP_EXTRA=HOST:PORT sends the same RTP a second time (a second player, measurements).
# Statistics of the link on stderr every 2 s; the receiver lines are logged to $HZ_LOG (default /tmp/hz_rx.log).
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
bin=$here/target/release/hz_rx
test -x "$bin" || cargo build --release --manifest-path "$here/Cargo.toml"
port=${1:-}
dest=${2:-127.0.0.1:5600}
"$bin" ${port:+"$port"} --log "${HZ_LOG:-/tmp/hz_rx.log}" |
    ffmpeg -hide_banner -loglevel warning -fflags nobuffer -flags low_delay -probesize 32 -analyzeduration 0 -use_wallclock_as_timestamps 1 \
        -f hevc -i - -c copy -an -f rtp -payload_type 96 "rtp://$dest?pkt_size=1200" \
        ${HZ_RTP_EXTRA:+-c copy -an -f rtp -payload_type 96 "rtp://$HZ_RTP_EXTRA?pkt_size=1200"}
