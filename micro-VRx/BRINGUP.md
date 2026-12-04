# micro-VRx bring-up, from a blank board

From a newly assembled board with an empty RP2354A to decoded video from a micro-VTx. Each step says how to check it
before you go on. **Verification status** at the end says which steps were run on real hardware and which were not.

```
 computer ──USB──► RP2354A (2 MB in-package flash) ──SPI──► LR2021 (receive only) ◄── antenna
```

There is no RV1103 or NAND on this board. The whole system is the RP2354A firmware.

## 0. What you need

| | |
| --- | --- |
| Computer | any Linux (a Raspberry Pi 5 or an x86 PC) |
| Packages | `cmake ninja-build gcc-arm-none-eabi libnewlib-arm-none-eabi python3 python3-serial picotool ffmpeg` |
| pico-sdk | 2.2.0, `PICO_SDK_PATH` set |
| USB access | picotool needs the boot ROM's device (`2e8a:000f`): a udev rule (picotool's `udev/60-picotool.rules`) or root |
| Antenna | on the RF connector. Keep the board a few metres from a transmitter, or use an attenuator: the front end can be overdriven up close |

## 1. Hardware checks (unpowered, then powered)

1. Look for solder bridges on the RP2354A (QFN60) and the LR2021. Check the RFO → VR_PA inductor position is
   **empty** (DNP). This firmware assumes it is: it never sets up the PA.
2. Plug in USB and measure 3V3, and 1V1 at the RP2354A's DVDD. If the board heats up or the rails are low,
   unplug at once.
3. The 32 MHz TCXO on the LR2021's XTA is supplied from 3V3. Check it has 3V3. Its output only runs once the chip
   is set up, so measure that in step 4.
4. Wiring the firmware relies on (`radio_firmware/src/board.h`, `HZ_BOARD_MICRO_VRX`):

   | RP2354A | LR2021 |
   | --- | --- |
   | GP5 | NSS |
   | GP18 | SCK |
   | GP19 | MOSI |
   | GP16 | MISO |
   | GP26 | BUSY |
   | GP27 | DIO9 (IRQ) |
   | GP9 | NRESET |

## 2. First USB connection: the boot ROM

An RP2354A with empty flash starts its **boot ROM USB mode (BOOTSEL)** by itself. The board has no BOOTSEL or reset
button and no SWD, so this is how it gets its first firmware.

```sh
lsusb | grep 2e8a:000f      # Raspberry Pi RP2350 Boot
picotool info -a            # chip RP2350, package QFN60 (A), flash 2 MB
```

The serial number picotool shows is the chip id. Later the firmware uses it as its USB serial number.

If nothing shows up: check USB D+/D- and the 12 MHz crystal (the boot ROM needs it for USB). Check the board is not
being held in reset (RUN).

## 3. Build

```sh
cd micro-add
cmake -S micro-VRx -B micro-VRx/build -G Ninja -DCMAKE_BUILD_TYPE=Release && ninja -C micro-VRx/build
```

The output is `micro-VRx/build/micro_vrx.uf2` (`.elf`, `.bin`). The boot frequency is 915 MHz (`HZ_FREQ_HZ` in
`micro-VRx/CMakeLists.txt`) and must match the transmitter's. `micro-VTx/build_all.sh` builds this firmware too.

## 4. Flash and first start

```sh
sh micro-VRx/flash.sh            # the board is already in BOOTSEL: picotool load, verify, run
```

After that the board is a USB serial device: **"Horizon micro-VRx receiver"**, vid 2e8a, its serial number is the chip
id, `/dev/ttyACM*`. Later updates use the same command: `flash.sh` opens the port at 1200 baud, which reboots the board
into BOOTSEL, then loads the new firmware.

**Check** in a serial terminal (`python3 -m serial.tools.miniterm /dev/ttyACM0 115200`, then type `W` and Enter):

```
W board=micro-vrx board_id=6 fw=micro_vrx git=... fmt=5 uid=<chip id> radio=ok
```

Every second there is also a status line: `S ok=... crc=... miss=... locked=0 ... tx_blocked=0`. `tx_blocked` must stay
**0**. It counts transmit commands the firmware stopped before they reached the radio.

| `radio=` | Meaning, where to look |
| --- | --- |
| `ok` | LR2021 up: firmware version read, calibrated, in receive |
| `busy_stuck_high` | BUSY (GP26) never went low after reset: NRESET (GP9), the LR2021's supply, BUSY wiring |
| `spi_no_response` | no version over SPI: NSS GP5, SCK GP18, MOSI GP19, MISO GP16 |
| `init_failed` | it answers, set-up failed: the TCXO (3V3 supply, output on XTA), the LR2021's supply decoupling |

**Important:** the board has no BOOTSEL button. If it ever runs firmware with no USB serial port (or firmware that
hangs before USB), `flash.sh` can no longer reach it. The way back is hardware: hold QSPI_SS (the flash chip-select) low
while you plug in USB, and the chip starts in BOOTSEL. Only load firmware built from this folder.

## 5. The link, with a micro-VTx

Bring up the micro-VTx (`micro-VTx/BRINGUP.md`) on the same frequency, then:

```sh
python3 micro-VRx/rx_check.py --seconds 30 --out capture.hevc
ffplay capture.hevc        # or: ffmpeg -i capture.hevc -frames:v 1 frame.png
```

`RESULT PASS` means: radio up, locked, `tx_blocked=0`, no lost video packet, and ffmpeg decodes without messages. It
also prints RSSI / SNR and the TX power the transmitter announces.

| Symptom | Where to look |
| --- | --- |
| `locked=0`, `ok=` stays 0 | same frequency on both (`config freq_hz=`), same callsign / link ID (`link=`), transmitter on air (micro-VTx `service.sh log`), antennas |
| `crc=` counting up, low SNR | antenna / match on the receive path, distance, interference |
| very high RSSI and errors | too close to the transmitter: move it away or attenuate |
| `tx_blocked` > 0 | a transmit command was asked for. The radio still did not transmit. Report it: it should never happen |

## 6. Receive-only behaviour (on purpose)

Because the PA has no supply, this build:

- skips the PA-offset calibration and never sets up the PA;
- drops every transmit command before it reaches the LR2021;
- answers `P` (power) and `I` (callsign) with `C fail receive-only board ...`, and `F` / `H` too while there is a link.

Change link settings on the transmitter. This receiver follows what it announces. Details: `README.md`.

## Verification status (2026-12-04)

| Step | Status |
| --- | --- |
| 1 Wiring as in the table, inductor DNP | Matches the board (it runs this firmware; the PA-offset calibration fails on it, as expected with no inductor) |
| 2 A **blank** RP2354A in BOOTSEL | **Not run.** The board already had firmware. It was put into BOOTSEL with the 1200-baud reset, which is the same boot ROM mode a blank chip starts in |
| 3 Build | Run |
| 4 `flash.sh`, `W` line `radio=ok`, `tx_blocked=0` | Run (several times) |
| 4 QSPI_SS recovery | Not run (no need) |
| 5 Link with a micro-VTx at 868 and 915 MHz, error-free decode | Run |
