# HORIZON SDR: LoRa and FLRC

The PHY is pinned as the [lora_flrc_sdr](https://github.com/ipmgroup/lora_flrc_sdr) Git submodule.
From the HORIZON root, using Python 3.10+ and a C compiler:

```sh
git submodule update --init --recursive -- sdr/lora_flrc_sdr
cd sdr
python3 -m venv .venv
. .venv/bin/activate
python -m pip install "numpy>=1.24" "scipy>=1.11"
gcc -O3 -Wall -Werror -fPIC -shared viterbi.c -o hz_viterbi.so
OPENBLAS_NUM_THREADS=1 python -m unittest -v
```

`phy.py` loads the checkout directly. Do not install a separate PHY wheel. After switching revisions, rerun the
submodule update from the root. Non-SDR builds do not need the submodule. For hardware add libiio 0.26 Python
bindings. Capture and live reception need libiio. The receiver scripts do not transmit. See below for the separate
conducted TX test. Stop other users of the SDR first: AD9361 RX1 and RX2 share LO and sample clock. Capture temporarily
changes RX tuning, gain and sampling; check restored values. Use only with an authorized fixed-channel link.

```sh
export OPENBLAS_NUM_THREADS=1
python -m unittest -v
python capture.py "$IIO_URI" "$SDR_SERIAL" 35 "$DATA/rx1.npz"
python receive.py "$DATA/rx1.npz" --out "$DATA/packets.bin"
```

Use a new external data path for each run. The two-SDR check exits nonzero on missing or unexpected packets.
Use `set -o pipefail` in Bash when piping the result. RX1 is voltage0/1 I/Q. Output is concatenated 255-byte PHY
payloads, not decoded video. The discontinuity count includes command slots (`CMD_PERIOD` = 64); these slots are
not ordinary 255-byte transmissions. No timing interpolation or substitution of missed frames.

## Finite SDR TX to a HORIZON Ground

`transmit.py` sends a file, not live camera video. Stop other IIO applications. Match the fixed-channel Ground
firmware, frequency and link ID (1..65535). **Restart `hz_rx` before every burst.** The video ID resets at the
start of each burst, so a running `hz_rx` can suppress repeated packets as duplicates.

Choose exactly one RF path. For 868 MHz use only TX1 via 40 + 40 dB to the LR2021 low-band port. For 2440 MHz
use `--conducted-tx2-80db` for TX2 via 80 dB of attenuation, or `--antenna-tx2-2440` for the TX2 antenna setup
(no external PA). Verify local authorization, antenna connection and EIRP before antenna use. The gain setting is
not a calibrated radiated power. The inactive channel is attenuated and the TX LO powers down after each burst.
Offsets -23350/-65700 Hz and LoRa clock correction +26.9 ppm are bench-specific.

```sh
python transmit.py "$IIO_URI" "$SDR_SERIAL" video.bin --link "$LINK_ID" --mod lora --conducted-tx1-80db
```

For FLRC use `--mod flrc` (520 kbit/s, BT1, CR 1/2).

Input: concatenated Annex B HEVC access units, each ending in `00 00 00 01 46 01 50`, at most 190000 bytes.
Frames are sent at packet capacity, not at original timestamps. Four idle packets precede video. No block parity,
hopping or uplink. The LR2021 implicit SF5 data starts one chip later than the nominal ToA boundary.

## Two SDRs, conducted only

Connect ETH TX1 to USB RX and USB TX to ETH RX1, each via its own 80 dB chain. No antennas or amps. Run one direction
at a time; mute both TX LOs first. Use the same input format as transmit.py. Only the two-SDR test (`dual.py`)
allows `--link 0`. Initialize the PHY submodule and build hz_rx and the FLRC accelerator as described below.
Start a fresh `hz_rx` for each burst, as in this example from sdr/:

```sh
export OPENBLAS_NUM_THREADS=1 HZ_KEEPALIVE_MS=0
python dual.py --conducted-tx1-rx1-80db "$TX_URI" "$TX_SERIAL" "$RX_URI" "$RX_SERIAL" \
    868 lora 57 1550 video.bin "$NEW_DIR" --link "$LINK_ID" | \
    ../linux_receiver/target/release/hz_rx - --rtp 127.0.0.1:5600
```

The receiver runs on port 1 on both bands. Use a new external output directory per run. rx.iq is interleaved
little-endian signed int16 I,Q at 4 MS/s including a TX-off baseline. result.json compares full CRC-valid packets
against the transmitted bytes after decoding. The decoder does not use expected packets. Check the receiver logs
for video frame counts; short bursts can finish while QGC is restarting its UDP pipeline.

| TX -> RX | MHz | RX gain dB | TX offset Hz | TX setting dB |
|---|---:|---:|---:|---:|
| ETH -> USB | 868 | 57 | +1550 | -18 |
| USB -> ETH | 868 | 61 | -1550 | -18 |
| ETH -> USB | 2440 | 54 | +4330 | -5 |
| USB -> ETH | 2440 | 60 | -4330 | -5 |

## Continuous video to QGroundControl

Build from the repository root with `cargo build --release --manifest-path linux_receiver/Cargo.toml`.
Use the same Python environment as above. Select UDP H.265 on 0.0.0.0:5600 in QGroundControl. Set LINK_ID to the
configured transmitter link ID (K profile, 1..65535), not its callsign. From sdr/:

```sh
export OPENBLAS_NUM_THREADS=1 HZ_KEEPALIVE_MS=0
python live.py "$IIO_URI" "$SDR_SERIAL" 35 --link "$LINK_ID" | \
    ../linux_receiver/target/release/hz_rx - --rtp 127.0.0.1:5600
```

Ctrl+C stops the foreground pipeline and restores RX settings. Add `--seconds 30` to live.py for a bounded run.
The duration must be finite and nonnegative; zero means no time limit. DMA reads overlap decoding. Only PHY CRC-valid
packets go to hz_rx; its miss/CRC counters cannot measure RF PER. Its video lost and fec_rebuilt counters refer to the
video layer. RSSI/SNR are unavailable. Ignore absolute timestamp latency unless the Luckfox and PC clocks have been
aligned with HZ_CLOCK_OFFSET_US. No synthetic keepalives are sent.

## Dual-band reception and FLRC

Build the fixed-length Viterbi accelerator before tests in sdr/:
`gcc -O3 -Wall -Werror -fPIC -shared viterbi.c -o hz_viterbi.so`. The binary is local only.
Both capture.py and live.py accept `--band 868` (RX1, default) or `--band 2440`
(RX2); only one is active at a time. Both use 4 MS/s. For FLRC use live.py, not receive.py. This implementation targets
520 kbit/s CR 1/2 BT1 only. Only FLRC accepts `--offset`; use a finite measured carrier offset in Hz, not a universal
oscillator correction.

```sh
python live.py "$IIO_URI" "$SDR_SERIAL" 46 --band 2440 --mod flrc --offset -66000 --link "$LINK_ID" | \
    HZ_KEEPALIVE_MS=0 ../linux_receiver/target/release/hz_rx - --rtp 127.0.0.1:5600
```
