# linux_receiver: Horizon video on a Linux computer and in QGroundControl

The Windows app (`desktop_receiver/`) needs Windows to render and decode. This folder is the same receiver for Linux:
`hz_rx` compiles the app's own engine (`desktop_receiver/src/engine.rs`) unchanged. That engine repairs packets with
the in-packet RS code, checks the link ID, rebuilds lost packets with the block FEC and cuts the stream at the AUDs.
`hz_rx` writes the resulting H.265 to stdout. `hz_qgc.sh` repackages that H.265 as RTP over UDP without re-encoding it,
so QGroundControl or any RTP player can show it.

```
Ground (USB serial) -> hz_rx (engine.rs: RS, link ID, block FEC) -> H.265 Annex-B -> ffmpeg -c copy -> RTP/UDP :5600 -> QGC
```

## Build and run

```sh
cargo build --release --manifest-path linux_receiver/Cargo.toml
sh linux_receiver/hz_qgc.sh                    # first Horizon receiver in /dev/serial/by-id, to 127.0.0.1:5600
sh linux_receiver/hz_qgc.sh /dev/ttyACM0 192.168.1.20:5600
linux_receiver/target/release/hz_rx > video.h265          # raw H.265 only
linux_receiver/target/release/hz_rx - < capture.rxlog > video.h265   # a saved capture (receiver lines)
```

`hz_rx` prints the link state to stderr every 2 s: locked, fps, video kbit/s, packets (ok / radio CRC failed / repaired
by RS / dropped), misses, video packets lost after the block FEC and rebuilt by it, RSSI and SNR. `--log FILE` saves the
receiver lines, and `hz_rx -` or `micro-VRx/rx_check.py` can replay them.

## On a Luckfox Pico (ground computer)

`hz_rx --rtp HOST:PORT` sends the video as RTP/UDP itself (RFC 7798, payload type 96, each access unit stamped with
its arrival time), so no ffmpeg is needed. That is the form for a Luckfox Pico on the ground side: it forwards the
picture over its USB network to a PC, a tablet or a phone running QGroundControl. `--rtp` can be given twice.

```sh
rustup target add armv7-unknown-linux-musleabihf
CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=rust-lld \
    cargo build --release --target armv7-unknown-linux-musleabihf --manifest-path linux_receiver/Cargo.toml
scp linux_receiver/target/armv7-unknown-linux-musleabihf/release/hz_rx root@172.32.0.94:/tmp/
```

The binary is static (musl), so it runs on the board's uClibc system as it is. Bench check (Luckfox Pico Mini,
RV1103): a 22 s capture of FLRC 2600 is processed in 0.9 s of CPU (~4 %), and the RTP stream received on the PC
decodes to the same 541 pictures, frame for frame (framemd5), as `hz_rx` on the PC.

## Transmitter settings

Run `hz_vtx` with `--columns off` (keyframes every `--keyint` frames, `pico2/horizon_vtx.conf` sets it). The column
refresh, the transmitter's default, sends a keyframe only at the start: ffmpeg in `hz_qgc.sh` and QGC need one to
begin, so with it QGC stays at "waiting for video" when it starts after the transmitter.

## Latency

`hz_qgc.sh` gives every access unit the computer's arrival time as its RTP timestamp
(`-use_wallclock_as_timestamps 1`). Without that option ffmpeg stamps the frames at a fixed 25 fps. The camera
actually delivers 25–27 fps, so the stamps fall behind real time by ~0.13 s every second (−7.7 s after 60 s). QGC
then paces playback by those stamps, and the picture lags further behind the longer it runs.

`hz_rx` measures the link delay itself when the transmitter runs with `--stamp`. Set `HZ_CLOCK_OFFSET_US` to the
transmitter's clock minus this computer's clock: the Luckfox has no RTC or NTP. It then prints
`latency TX stamp -> AU out` every 2 s. Bench value (pico2, LoRa SF5): median ~100 ms, min ~30, max ~350 ms. Most of
it is the sender queue: one 17.5 ms slot carries 231 video bytes, and a keyframe needs several slots.

## QGroundControl

In *Application Settings → General → Video*:

- **Source:** `UDP h.265 Video Stream`
- **URL:** `0.0.0.0:5600`
- **Low latency mode:** on

These are the keys in `~/.config/QGroundControl/QGroundControl.ini`:

```ini
[Video]
videoSource=UDP h.265 Video Stream
udpUrl=0.0.0.0:5600
lowLatencyMode=true
```

Quick check without QGC:

```sh
gst-launch-1.0 udpsrc port=5600 caps="application/x-rtp,media=video,clock-rate=90000,encoding-name=H265,payload=96" \
  ! rtph265depay ! h265parse ! avdec_h265 ! videoconvert ! autovideosink sync=false
```

### Link loss: the keyframe keep-alive

QGroundControl (5.1.5) stops and restarts its UDP video pipeline when no frame came for 3 s. Sometimes that restart
runs twice, and afterwards the picture stays ~3.6 s behind until QGC is restarted (measured on the bench: 2 of ~35
transmitter pauses of 5 s; a second GStreamer player on the same RTP showed the same frames at ~216 ms at the time).

`hz_rx` therefore never lets the stream stop. When no video came for `HZ_KEEPALIVE_MS` (default 1500 ms, `0` = off),
it sends the latest keyframe again, with the VPS/SPS/PPS, once a second until the link is back. QGC keeps showing a
still picture either way. With the keep-alive that picture is the latest keyframe, at most one keyframe interval (2 s)
older than the last frame, and QGC's pipeline is never restarted. `keepalive=` in the statistics counts the repeats.
`HZ_RTP_EXTRA=HOST:PORT` (hz_qgc.sh) sends the same RTP to a second player as well, for comparisons.

## Bench result (2026-12-13, board 8: Pico 2 + Core2021-HF)

Setup: `hz_vtx` on a Luckfox Pico Mini B (SC3336) sends through `pico2_tx` at 868 MHz and −9.5 dBm to `pico2_rx` on
USB.

- **Packets:** RSSI −68 dBm, SNR around 11 dB. 0.4 % of the packets were missed (reason `O`), and the block FEC 8+4
  rebuilt every lost video packet: `video lost=0`.
- **Capture, 40 s:** the H.265 written from the first VPS decodes with ffmpeg without a single message, 1016 frames of
  576×320.
- **RTP → GStreamer:** 25–30 fps, 0 frames dropped.
- **QGroundControl v5.1.5 (AppImage, Ubuntu):** the live camera picture shows in the Fly view.