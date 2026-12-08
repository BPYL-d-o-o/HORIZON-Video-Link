# micro-VTx

The Horizon transmitter on the **micro-VTx** board: a Luckfox Pico Mini (RV1103, Luckfox Buildroot on SPI NAND)
with a camera, an RP2354A radio controller and an LR2021. Everything is this tree's own code, unchanged:
`hz_vtx` (`transmitter/`, the Luckfox camera and hardware H.265 encoder), the transmitter firmware
(`radio_firmware/src`, the same code as `air_radio`) and the Luckfox service scripts (`luckfox_image/`). Same radio
settings, slots, block FEC and over-the-air format as the Horizon Dev Air (`format/README.md`).

**From a blank board:** see [BRINGUP.md](BRINGUP.md). The NAND image (build, scan, flash): [NAND.md](NAND.md).

## Hardware

| RV1103 | RP2354A | Use |
| --- | --- | --- |
| GPIO1_C0 SPI0_M0_CS0 | GP13 | host link chip-select |
| GPIO1_C1 SPI0_M0_CLK | GP10 | host link clock (SPI mode 0, PIO slave on the RP2354A) |
| GPIO1_C2 SPI0_M0_MOSI | GP11 | video records into the RP2354A |
| GPIO1_C3 SPI0_M0_MISO | GP8 | status frame out of the RP2354A |
| GPIO1_C6 | GP14 | not used by the protocol (input) |
| GPIO1_D2 (gpiochip1 line 26) | SWCLK | flashing |
| GPIO1_D3 (gpiochip1 line 27) | SWDIO | flashing |
| GPIO1_C7 | RUN | reset (not needed: the flash resets over SWD) |

LR2021 on the RP2354A: SPI0, GP16 MISO, GP18 SCK, GP19 MOSI, GP5 NSS, GP26 BUSY, GP27 IRQ (= DIO9), GP9 NRESET. TCXO
1.8 V, LDO mode, DIO6 = LF RF switch: the Horizon HAT's set-up. The RP2354A has **no USB** on this board. The RV1103
flashes it over SWD. Firmware board entry: `radio_firmware/src/board.h`, `HZ_BOARD_MICRO_VTX` (5). It runs at 160 MHz,
as the Air (radio SPI 16 MHz).

## Build

```sh
PICO_SDK_PATH=~/pico-sdk sh micro-VTx/build_all.sh
```

This builds `micro-VTx/build/micro_vtx.elf` (+ `.bin`), the micro-VRx firmware, and `transmitter/build/hz_vtx` with its
host tests. `hz_vtx` links against the board's own Rockit / rkaiq. Copy them once from the board with
`sh luckfox_image/install.sh --pull-libs`, then move the two `.so` files into `transmitter/build/targetlib/`. On a host
that cannot run the Luckfox SDK's x86-64 gcc (a Raspberry Pi without box64), `build_all.sh` uses
`micro-VTx/tools/rk-clang.sh`: clang + lld against the SDK's uClibc sysroot. Three settings there keep the RV1103's
uClibc loader working. Each one crashed `hz_vtx` without it, and the script's header explains why.

Boot TX power: -19 (-9.5 dBm, the LR2021 minimum), because the board is powered over the Luckfox's USB port. Build with
`-DHZ_MICRO_VTX_TX_POWER=44` for a supply that carries the PA current, or change it at run time (below). Boot frequency:
915 MHz (set in `micro-VTx/CMakeLists.txt`; `-DHZ_FREQ_HZ=...` for another). Transmitter and receiver must agree.

## Flash and update

A board gets Horizon once, by flashing the NAND image over USB ([NAND.md](NAND.md), or the setup site's *Flash over
USB*). After that the setup site updates it over USB serial (*Already set up*), and the radio settings stay.
`luckfox_image/rp2354_update.sh` re-flashes the RP2354A over SWD at boot whenever the installed firmware changed.
Callsign, frequency, power, hopping and camera orientation are set on the setup site's Pair page.

## Bench result (2026-12-04)

`hz_vtx`: 26 fps from the camera, 576×320 H.265 at ~59 kbit/s, block FEC 8+4. RP2354A: a packet in every 17.54 ms
slot (280 per 5 s), `fail=0 bad=0 spi_errors=0`, 868 MHz and then 915 MHz, -9.5 dBm. Received by a micro-VRx with 0 lost packets and
error-free decoding (`micro-VRx/rx_check.py`). After a reboot of the RV1103, the transmitter is back in ~14 s without
a re-flash. The TX power set from the Luckfox (0 / -19) is reported by the receiver.
