# micro-VRx

The Horizon receiver for the **micro-VRx** board: the receiver firmware of this tree (`radio_firmware/src`, the same
code as `hat_rx` and `ground_unit`), built for this board. Same radio settings, slots and over-the-air format as every
other Horizon receiver (`format/README.md`): it works with any Horizon transmitter on the same frequency and callsign,
the micro-VTx included, and with the receiver apps.

**From a blank board:** see [BRINGUP.md](BRINGUP.md).

## Hardware

| | |
| --- | --- |
| MCU | RP2354A (QFN60, 2 MB in-package flash). USB only: no BOOTSEL / reset button, no SWD, no LED |
| Radio | LR2021, bare chip (no module), LDO mode, 32 MHz TCXO on XTA supplied from 3V3 (VTCXO unused) |
| LR2021 wiring | SPI0: GP16 MISO, GP18 SCK, GP19 MOSI, GP5 NSS; GP26 BUSY, GP27 IRQ (= DIO9), GP9 NRESET. The Horizon HAT's GPIOs |
| Transmit | **impossible**: the RFO → VR_PA inductor is not fitted (DNP), so the PA has no supply |

Firmware board entry: `radio_firmware/src/board.h`, `HZ_BOARD_MICRO_VRX` (6).

## Receive only

The board has no PA supply. The build (`HZ_RX_ONLY`) changes these things against `hat_rx`:

- **No PA-offset calibration.** It fails without the inductor (LR2021 error bit 11). Every other calibration still
  runs. The PA is never set up (no `SetPaConfig` / `SetTxParams`).
- **Transmit commands are dropped in the HAL** before they reach the chip (`radio_hal.c`): SetTx 0x020D,
  SetTxTestMode 0x020E, ConfigureAutoTxRx 0x0211, BLE SetTx 0x0262. Their count is `tx_blocked=` on every `S` status
  line and **must stay 0**.
- **No uplink.** `P` (power) and `I` (callsign) answer `C fail receive-only board: no uplink ...`. `F` and `H` do the
  same while there is a link. Without a link, `F`, `L` and `H` retune this receiver only, as on every receiver. Make
  link changes on the **transmitter** (micro-VTx: `service.sh power`, `hz_vtx --freq / --hop`). This receiver follows
  what the transmitter announces (TX power, hop plan).
- The 2.4 GHz front-end pins of the NiceRF module (DIO5/7/8) are left alone (bare chip). DIO6 is still set up as the LF
  RF switch, which only goes high while transmitting on the LF path, and that never happens here.

Everything else is the stock receiver: acquisition and tracking, packets to USB (`P` / `E` / `M` lines), the pairing
profile `K` (flash, end of 2 MB), `W` identity: `board=micro-vrx fw=micro_vrx`. Its USB product name is
"Horizon micro-VRx receiver".

## Build and flash

```sh
cmake -S micro-VRx -B micro-VRx/build -G Ninja -DCMAKE_BUILD_TYPE=Release && ninja -C micro-VRx/build
sh micro-VRx/flash.sh [SERIAL]          # 1200-baud reset into BOOTSEL, then picotool load + run
```

Boot frequency: 915 MHz (set in `micro-VRx/CMakeLists.txt`). Build another with e.g. `-DHZ_FREQ_HZ=868000000`;
transmitter and receiver must boot on the same one. `micro-VTx/build_all.sh` builds both boards' firmware and `hz_vtx`.

## Check the link

```sh
python3 micro-VRx/rx_check.py --seconds 30 [--out capture.hevc]
```

The script listens to the board and checks every packet against the format's reference code (`format/packet.py`):
the CRC-16 keyed with the link ID, and RS repair of packets that failed the radio CRC. It then rebuilds the H.265 stream
and decodes it with ffmpeg. It prints PASS only when the radio is up, the receiver is locked, `tx_blocked=0`, no video
packet was lost and ffmpeg decodes without a message.

Bench result (2026-12-04, micro-VTx at -9.5 dBm, 868 MHz, 30 s; the same at 915 MHz: 1686 packets, 0 lost, 714 frames): 1686 packets, 0 misses, 0 CRC failures, 1078 of 1078
video packets, 774 frames at 576×320 decoded without an error. RSSI -58.6 dBm, SNR 10.6 dB. LR2021 firmware 1.24, no
chip errors after start-up.
