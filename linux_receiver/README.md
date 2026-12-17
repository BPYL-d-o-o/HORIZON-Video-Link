# linux_receiver: Horizon video on a Linux computer and in QGroundControl

The Windows app (`desktop_receiver/`) needs Windows to render and decode. This folder is the same receiver for Linux:
`hz_rx` compiles the app's own engine (`desktop_receiver/src/engine.rs`) unchanged. That engine repairs packets with
the in-packet RS code, checks the link ID, rebuilds lost packets with the block FEC and cuts the stream at the AUDs.
`hz_rx` writes the resulting H.265 to stdout, or with `--rtp` sends it as RTP over UDP itself, without re-encoding it,
so QGroundControl or any RTP player can show it. `hz_qgc.sh` runs it that way.

```
Ground (USB serial, or SPI to a Luckfox) -> hz_rx (engine.rs: RS, link ID, block FEC) -> RTP/UDP :5600 -> QGC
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

## RTP without ffmpeg

`hz_rx --rtp HOST:PORT` sends the video as RTP/UDP itself (RFC 7798, payload type 96, each access unit stamped with
its arrival time). `--rtp` can be given twice. Without ffmpeg in between the picture comes ~35-50 ms sooner (bench,
FLRC 2600, lens to QGC, median of 3 x 600 frames: 216 ms through ffmpeg, 168-184 ms with `--rtp`).

## On a Luckfox Pico (ground computer)

The receiver Pico 2 also sends its output over SPI (`pico2_rx` / `pico2_rx_flrc`, `radio_firmware/src/host_out.c`)
on the same pins and wires as the transmitter's host link (board 7: Luckfox pins 6-10 to GP11-15). A Luckfox Pico
then runs `hz_rx --spi /dev/spidev0.0 --rtp HOST:PORT` and forwards the picture over its USB network to a PC, a tablet
or a phone running QGroundControl. USB on the Pico 2 keeps working at the same time.

```sh
rustup target add armv7-unknown-linux-musleabihf
CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=rust-lld \
    cargo build --release --target armv7-unknown-linux-musleabihf --manifest-path linux_receiver/Cargo.toml
scp linux_receiver/target/armv7-unknown-linux-musleabihf/release/hz_rx root@LUCKFOX:/tmp/
```

```sh
# by hand on the Luckfox (SPI0 enabled in /etc/luckfox.cfg); --spi-hz default 10 MHz
/tmp/hz_rx --spi /dev/spidev0.0 --rtp 172.32.255.255:5600
# or as a service started at boot (from the computer): builds hz_rx and usb_f_ecm.ko, copies them, installs
# /etc/init.d/S99horizon_rx and the ECM hook (LUCKFOX: ssh name or root@address of the ground Luckfox)
LUCKFOX_SDK=~/luckfox-pico sh pico2/install_luckfox_rx.sh LUCKFOX
```

The Luckfox's USB network is switched from RNDIS to CDC ECM (`pico2/usb_ecm.sh`; `usb_f_ecm.ko` is not in the stock
image, `pico2/luckfox_modules/build_ecm.sh` builds it from the Luckfox SDK during the install, or `HZ_ECM_KO=` points
to one built before; `HZ_ECM=0` keeps RNDIS, PC only): Android has no RNDIS host driver but takes ECM, and the
Luckfox hands out an address by DHCP. `hz_rx` sends to the broadcast of the board's /16 (172.32.255.255:5600 for the
stock 172.32.x.x), so a PC with a static address in that /16, a tablet or a phone gets the picture in QGC (UDP
h.265, port 5600) without any setting. Checked: PC (184 ms median, as with RNDIS), a Galaxy Tab S3 (Android 9) and a
Pixel 7 (Android 17). Android 9 on Samsung drops Wi-Fi while this Ethernet is up; the Pixel 7 keeps both.

The service (`/userdata/horizon_rx/service.sh start|stop|status|log`) restarts `hz_rx` if it exits and takes its
arguments from `/userdata/horizon_rx/horizon_rx.conf` (`HZ_RX_ARGS`: SPI clock, RTP destinations). On the bench the
video reached QGC again 19 s after `reboot`.

Byte boundary: the Pico 2 restores it at the end of every SPI transfer (CS rising; `spi_resync=` in its S line),
and `hz_rx --spi` also realigns in software if blocks stop looking like text. Bench: five 4-clock glitches on SCK,
each repaired by the next CS (`spi_resync=` +1), no damaged line; a Luckfox reboot with the Pico running needs no
realignment.

The binary is static (musl), so it runs on the board's uClibc system as it is. The Pico 2 sends 0x00 while it has
nothing; `hz_rx` drops those and any line with non-printable bytes (`damaged_lines=` in the statistics).

Bench (Luckfox Pico Mini, RV1103, FLRC 2600 at 2.4 GHz): `hz_rx` uses ~8-9 % CPU. Over 12 s, 5749 of 5749 packet lines
read over SPI at 10 MHz were identical to the same packets read over USB; `video lost=0`. Lens to QGC on the PC:

| Ground path | p10 / median / p90, ms |
|---|---|
| Pico 2 -> USB -> PC: `hz_rx` -> ffmpeg -> RTP | 184 / 216 / 264 |
| Pico 2 -> USB -> PC: `hz_rx --rtp` | 136-152 / 168-184 / 216 |
| Pico 2 -> SPI -> Luckfox: `hz_rx --rtp` -> USB network -> PC | 136-152 / 184 / 216-232 |

## Transmitter settings

Run `hz_vtx` with `--columns off` (keyframes every `--keyint` frames, `pico2/horizon_vtx.conf` sets it). The column
refresh, the transmitter's default, sends a keyframe only at the start: QGC needs one to begin, so with it QGC stays
at "waiting for video" when it starts after the transmitter.

## Latency

Every access unit's RTP timestamp is the receiver's arrival time. A fixed frame rate would not do: the camera delivers
25–27 fps, and stamps at a fixed 25 fps fall behind real time by ~0.13 s every second (−7.7 s after 60 s), which QGC
turns into a picture that lags further the longer it runs (seen with ffmpeg without `-use_wallclock_as_timestamps`).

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

## Bench result (2026-12-13, board 7: Pico 2 + Core2021-HF)

Setup: `hz_vtx` on a Luckfox Pico Mini B (SC3336) sends through `pico2_tx` at 868 MHz and −9.5 dBm to `pico2_rx` on
USB.

- **Packets:** RSSI −68 dBm, SNR around 11 dB. 0.4 % of the packets were missed (reason `O`), and the block FEC 8+4
  rebuilt every lost video packet: `video lost=0`.
- **Capture, 40 s:** the H.265 written from the first VPS decodes with ffmpeg without a single message, 1016 frames of
  576×320.
- **RTP → GStreamer:** 25–30 fps, 0 frames dropped.
- **QGroundControl v5.1.5 (AppImage, Ubuntu):** the live camera picture shows in the Fly view.
