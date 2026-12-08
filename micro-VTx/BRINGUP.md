# micro-VTx bring-up, from a blank board

From a board with an empty SPI NAND (RV1103) and an empty RP2354A to live video on the air. One image, flashed over
USB, holds everything: the system, `hz_vtx`, and the RP2354A firmware, which the board flashes over SWD on its first
start. Each step says how to check it before you go on. **Verification status** at the end says which steps were run
on real hardware and which were not.

```
 computer ──USB──► Luckfox Pico Mini (RV1103, SPI NAND) ──SPI0──► RP2354A ──SPI──► LR2021 ──► antenna
                            │ camera                    └──SWD (GPIO1_D2/D3)──┘
```

## 0. What you need

| | |
| --- | --- |
| Computer | Windows (SocToolKit) or x86-64 Linux (`upgrade_tool`): see [NAND.md](NAND.md) |
| Image | `horizon-micro-vtx-VERSION.nand.img`: the setup site (Air unit → micro-VTx → *Flash over USB*), or built as in [NAND.md](NAND.md) |
| Antenna | on the RF connector **before the radio first powers up** (or a 50 Ω load / attenuator). The micro-VRx must not sit right next to it without attenuation |

## 1. Hardware checks (unpowered, then powered)

1. Look for solder bridges on the RP2354A (QFN60), the LR2021 and the SPI NAND.
2. Plug in USB and measure 3V3, and 1V1 at the RP2354A's DVDD. If the board heats up or the rails are low,
   unplug at once.
3. Wiring the software relies on (`radio_firmware/src/board.h`, `HZ_BOARD_MICRO_VTX`):

   | RV1103 | RP2354A | | RP2354A | LR2021 |
   | --- | --- | --- | --- | --- |
   | GPIO1_C0 SPI0_M0_CS0 | GP13 | | GP5 | NSS |
   | GPIO1_C1 SPI0_M0_CLK | GP10 | | GP18 | SCK |
   | GPIO1_C2 SPI0_M0_MOSI | GP11 | | GP19 | MOSI |
   | GPIO1_C3 SPI0_M0_MISO | GP8 | | GP16 | MISO |
   | GPIO1_C6 | GP14 (unused) | | GP26 | BUSY |
   | GPIO1_D2 | SWCLK | | GP27 | DIO9 (IRQ) |
   | GPIO1_D3 | SWDIO | | GP9 | NRESET |
   | GPIO1_C7 | RUN | | | TCXO 1.8 V, DIO6 = LF RF switch |
## 2. Flash the Horizon NAND image

Put the board in maskrom (a blank NAND does this by itself; otherwise hold the button next to the card slot while you
plug in USB) and write the image: [NAND.md](NAND.md), step 4, or the setup site's *Flash over USB*.

**Check:** about a minute after the reset (the first start flashes the RP2354A over SWD), the board shows up on USB as
**micro-VTx** with a serial port. On the setup site, Air unit → micro-VTx → *Already set up* → **Check the Air unit**:
every part passes (the camera only with one connected).

## 3. Pair

On the setup site's **Pair** page: callsign, frequency, power, hopping and camera orientation, saved on both boards.
Until then it identifies as N0CALL (debugging only) on its boot frequency and -9.5 dBm.

## 4. The link, with a micro-VRx

Bring up the micro-VRx (`micro-VRx/BRINGUP.md`) for the same frequency, then:

```sh
python3 micro-VRx/rx_check.py --seconds 30 --out capture.hevc
ffplay capture.hevc        # or: ffmpeg -i capture.hevc -frames:v 1 frame.png
```

`RESULT PASS`: locked, no lost video packets, ffmpeg decodes without errors. The receiver also shows the power the
transmitter announces (`tx_pwr=`).
## 5. When something fails

| Symptom | Where to look |
| --- | --- |
| No USB device at all, or no maskrom device with the button held | power, USB data lines, RV1103 crystal; the button; the Rockchip USB driver (Windows) |
| Flashing fails part-way | another USB cable or port; flash again (the button always gives maskrom) |
| No **micro-VTx** serial port after flashing | give it a minute (first start flashes the RP2354A); a USB cable without data lines |
| Check: the radio controller fails | SWD: SWCLK / SWDIO / GND (GPIO1_D2 / D3), RP2354A powered (1V1); host SPI0: CS GP13, CLK GP10, MOSI GP11, MISO GP8 |
| Check: the radio fails | LR2021 BUSY (GP26), NRESET (GP9), SPI (GP16/18/19, NSS GP5), TCXO (1.8 V), DIO9 → GP27 (IRQ), supply |
| Check: camera | the camera FPC, the sensor |

## Verification status (2026-12-05)

| Step | Status |
| --- | --- |
| 1 Wiring as in the table | Matches the board (it runs this software) |
| 2 Flashing with `upgrade_tool` from WSL, maskrom with the button on a NAND that already held a system | Run |
| 2 Flashing with SocToolKit on Windows; maskrom on a **blank** NAND | Not run |
| 4 Link with a micro-VRx, 868 and 915 MHz, error-free decode | Run (2026-12-04, on the earlier adb-installed setup with the same programs) |
