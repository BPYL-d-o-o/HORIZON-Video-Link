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

## Bench result (2026-12-13, board 7: Pico 2 + Core2021-HF)

Setup: `hz_vtx` on a Luckfox Pico Mini B (SC3336) sends through `pico2_tx` at 868 MHz and −9.5 dBm to `pico2_rx` on
USB.

- **Packets:** RSSI −68 dBm, SNR around 11 dB. 0.4 % of the packets were missed (reason `O`), and the block FEC 8+4
  rebuilt every lost video packet: `video lost=0`.
- **Capture, 40 s:** the H.265 written from the first VPS decodes with ffmpeg without a single message, 1016 frames of
  576×320.
- **RTP → GStreamer:** 25–30 fps, 0 frames dropped.
- **QGroundControl v5.1.5 (AppImage, Ubuntu):** the live camera picture shows in the Fly view.
